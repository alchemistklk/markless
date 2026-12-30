//! Static HTML for the reader. Only embedded images are resolved.
use anyhow::{Context, Result, ensure};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use base64::Engine;
use blitz_dom::DocumentConfig;
use blitz_dom::net::Resource;
use blitz_html::HtmlDocument;
use blitz_traits::net::{BoxedHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use image::{DynamicImage, RgbaImage};
use std::io::{Cursor, Read, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};

const STYLE: &str = r#"
html { color-scheme: dark; background: #202131; color: #d4d9e4; }
* { font-family: "JetBrainsMono Nerd Font Mono","JetBrainsMono NFM","PingFang SC","Hiragino Sans GB",monospace !important }
body { margin: 8px; font: 11px/1.65 "JetBrainsMono Nerd Font Mono","JetBrainsMono NFM","PingFang SC",monospace; overflow-wrap: anywhere }
pre,code { font-family: inherit; color:#3cd07d; white-space: pre-wrap }
a,h1,h2,h3 { color:#6faef1 } h1,h2,h3 { font-size:1.1em }
table { border-collapse: collapse } th,td { padding:4px 8px; border-bottom:1px solid #424653 } th {color:#e4c263}
img,svg { max-width:100% }
script,style,head,template { display:none }
"#;

// Use a one-shot invocation of this same executable. Blitz prints HTML
// diagnostics to stdout. Keep those and any failed layouts away from the TUI,
// and release the font collection when the last pixel has been painted.
pub fn render(source: &str, width: u32, cell_height: u16) -> Result<DynamicImage> {
    ensure!(source.len() <= 512 * 1024, "HTML too large");
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--internal-render-html")
        .arg(width.to_string())
        .arg(cell_height.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let write = child
        .stdin
        .take()
        .context("HTML input")?
        .write_all(source.as_bytes());
    let output = child.wait_with_output()?;
    write?;
    ensure!(output.status.success(), "HTML layout failed");
    // The worker ends with RGBA bytes and a little-endian row count.
    let (bytes, tail) = output
        .stdout
        .split_last_chunk::<4>()
        .context("HTML output")?;
    let height = u32::from_le_bytes(*tail);
    let len = usize::try_from(u64::from(width) * u64::from(height) * 4)?;
    ensure!(bytes.len() >= len, "Missing HTML pixels");
    let data = bytes[bytes.len() - len..].to_vec();
    Ok(DynamicImage::ImageRgba8(
        RgbaImage::from_raw(width, height, data).context("HTML shape")?,
    ))
}

/// Paint one HTML fragment to the parent reader's pipe.
///
/// # Errors
/// Returns an error for malformed dimensions, oversized pages or failed layout.
#[doc(hidden)]
pub fn paint_stdin(width: u32, cell_height: u16) -> Result<()> {
    let mut source = String::new();
    std::io::stdin()
        .take(512 * 1024 + 1)
        .read_to_string(&mut source)?;
    let image = paint(&source, width, cell_height)?;
    let mut output = std::io::stdout().lock();
    output.write_all(image.as_bytes())?;
    output.write_all(&image.height().to_le_bytes())?;
    Ok(())
}

struct EmbeddedImages(mpsc::Sender<Resource>);

impl NetProvider<Resource> for EmbeddedImages {
    fn fetch(&self, id: usize, request: Request, handler: BoxedHandler<Resource>) {
        let Some((kind, encoded)) = request.url.as_str().split_once(',') else {
            return;
        };
        if !matches!(
            kind,
            "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
        ) {
            return;
        }
        let Ok(data) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
            return;
        };
        let Ok(reader) = image::ImageReader::new(Cursor::new(&data)).with_guessed_format() else {
            return;
        };
        let Ok((w, h)) = reader.into_dimensions() else {
            return;
        };
        if w.saturating_mul(h) > 4_000_000 {
            return;
        }
        let sender = self.0.clone();
        handler.bytes(
            id,
            data.into(),
            Arc::new(move |_, result: Result<Resource, Option<String>>| {
                if let Ok(resource) = result {
                    let _ = sender.send(resource);
                }
            }),
        );
    }
}

fn paint(source: &str, width: u32, cell_height: u16) -> Result<DynamicImage> {
    ensure!(
        (1..=4096).contains(&width) && source.len() <= 512 * 1024,
        "HTML too large"
    );
    let scale = (f32::from(cell_height) / 14.5).clamp(1.0, 4.0);
    std::panic::catch_unwind(|| {
        let mut fonts = parley::FontContext::default();
        for face in [
            crate::fonts::mono(),
            (!source.is_ascii()).then(crate::fonts::cjk).flatten(),
        ]
        .into_iter()
        .flatten()
        {
            let data = parley::fontique::Blob::new(std::sync::Arc::new(face.data().clone()));
            fonts.collection.register_fonts(data, None);
        }
        let (tx, rx) = mpsc::channel();
        let config = DocumentConfig {
            net_provider: Some(Arc::new(EmbeddedImages(tx))),
            font_ctx: Some(fonts),
            ua_stylesheets: Some(vec![blitz_dom::DEFAULT_CSS.to_owned(), STYLE.to_owned()]),
            viewport: Some(Viewport::new(width, 800, scale, ColorScheme::Dark)),
            ..DocumentConfig::default()
        };
        let source = source.trim_start_matches('\u{feff}').trim_start();
        let markup;
        let input = if source
            .get(..9)
            .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"))
        {
            source
        } else {
            markup = format!("<!DOCTYPE html>{source}");
            &markup
        };
        let mut doc = HtmlDocument::from_html(input, config);
        for resource in rx.try_iter() {
            doc.load_resource(resource);
        }
        doc.resolve(0.0);
        let layout = doc.root_element().final_layout;
        let height = (layout.size.height.max(layout.content_size.height) * scale).ceil();
        ensure!(
            height.is_finite() && height > 0.0 && height <= 16384.0,
            "Invalid HTML height"
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height = height as u32;
        ensure!(width * height <= 8_000_000, "HTML exceeds pixel budget");
        let pixels = anyrender::render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| blitz_paint::paint_scene(scene, doc.as_ref(), f64::from(scale), width, height),
            width,
            height,
        );
        let buffer = RgbaImage::from_raw(width, height, pixels).context("Invalid HTML pixels")?;
        Ok(DynamicImage::ImageRgba8(buffer))
    })
    .map_err(|_| anyhow::anyhow!("HTML layout failed"))?
}

pub fn is_page(source: &str) -> bool {
    let start = source.trim_start_matches(['\u{feff}', ' ', '\n', '\r', '\t']);
    ["<!doctype html", "<html>", "<html "].iter().any(|prefix| {
        start
            .get(..prefix.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
    })
}

pub fn fence(content: &str) -> String {
    let longest = content
        .lines()
        .map(|line| line.trim_start().bytes().take_while(|&c| c == b'~').count())
        .max()
        .unwrap_or(0);
    let marker = "~".repeat(3.max(longest + 1));
    format!("{marker}html\n{content}\n{marker}")
}

pub fn requires_runtime(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    ["<script", "<video", "<iframe", "<canvas", "<audio"]
        .iter()
        .any(|tag| lower.contains(tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_static_css_without_script_execution() {
        let image = paint(
            r#"<style>body{margin:0}div{height:40px;background:#ff0000;width:50%}</style>
        <div></div><script>document.querySelector('div').remove()</script>"#,
            480,
            29,
        )
        .unwrap()
        .into_rgba8();
        assert_eq!(image.width(), 480);
        assert_eq!(image.get_pixel(50, 25).0, [255, 0, 0, 255]);
        assert_ne!(image.get_pixel(350, 25), image.get_pixel(50, 25));
        assert!(
            (76..=84).contains(&image.height()),
            "height {}",
            image.height()
        );
    }

    #[test]
    fn embedded_image_is_loaded_without_network() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
        let rendered = paint(
            &format!(r#"<img src="data:image/png;base64,{data}">"#),
            400,
            29,
        )
        .unwrap()
        .into_rgba8();
        // Vello's texture sampler can round a pure red sample to (254,1,1).
        assert!(
            rendered
                .pixels()
                .filter(|p| p[0] >= 250 && p[1] <= 5 && p[2] <= 5)
                .count()
                >= 64
        );
    }

    #[test]
    fn page_and_fence_boundaries_survive_embedded_markdown() {
        let source = "<!DOCTYPE html><pre>\n~~~\n```\n</pre>中";
        assert!(is_page(source));
        assert!(fence(source).starts_with("~~~~html"));
        let opts = crate::document::DiagramRenderOpts {
            html_as_images: true,
            ..Default::default()
        };
        for md in [
            source.to_owned(),
            fence(source),
            "<div>中文</div>".to_owned(),
        ] {
            let doc = crate::document::Document::parse_with_all_options_and_failures(
                &md,
                56,
                &std::collections::HashMap::new(),
                &opts,
            )
            .unwrap();
            assert_eq!(doc.images().len(), 1);
            assert_eq!(doc.images()[0].src, "html://0");
            assert!(doc.html_sources()["html://0"].contains('中'));
            assert_eq!(doc.source(), md);
        }
    }

    #[test]
    fn rejects_excessive_dimensions_before_allocating() {
        assert!(paint("<div style='height:100000px'></div>", 500, 29).is_err());
        assert!(paint("test", 65535, 29).is_err());
    }
}
