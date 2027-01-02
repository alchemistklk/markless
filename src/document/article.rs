//! Reader layout for standalone HTML articles. The DOM is discarded after
//! extracting text and references. Reflow only parses the small text layer.
use super::Document;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, ImageReader};
use scraper::{ElementRef, Html};
use std::collections::HashMap;
use std::fmt::Write;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_PIXELS: u32 = 8_000_000;

#[derive(Debug)]
enum Asset {
    Embedded(String),
    File(PathBuf),
}

impl Asset {
    fn new(src: &str, base: &Path) -> Option<Self> {
        let src = src.trim();
        if let Some(data) = src.strip_prefix("data:") {
            let (mime, bytes) = data.split_once(',')?;
            if !matches!(
                mime.to_ascii_lowercase().as_str(),
                "image/png;base64" | "image/jpeg;base64" | "image/webp;base64"
            ) || bytes.len() > MAX_IMAGE_BYTES * 4 / 3 + 4
            {
                return None;
            }
            return Some(Self::Embedded(bytes.split_ascii_whitespace().collect()));
        }
        let path = percent_encoding::percent_decode_str(src.split(['?', '#']).next()?)
            .decode_utf8()
            .ok()?;
        if path.is_empty()
            || path.contains(':')
            || path.contains(char::is_control)
            || Path::new(path.as_ref()).components().any(|c| {
                !matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            })
        {
            return None;
        }
        let root = base.canonicalize().ok()?;
        let file = root.join(path.as_ref()).canonicalize().ok()?;
        let meta = file.metadata().ok()?;
        (file.starts_with(root) && meta.is_file() && meta.len() <= MAX_IMAGE_BYTES as u64)
            .then_some(Self::File(file))
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Embedded(data) => STANDARD.decode(data).ok(),
            Self::File(path) => {
                use std::io::Read;
                let file = std::fs::File::open(path).ok()?;
                let mut bytes = Vec::new();
                file.take(MAX_IMAGE_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
                (bytes.len() <= MAX_IMAGE_BYTES).then_some(bytes)
            }
        }
    }

    fn dimensions(&self) -> Option<(u32, u32)> {
        match self {
            Self::Embedded(data) => {
                // PNG and most JPEG/WebP headers fit in the first few KiB.
                if let Some(prefix) = data.get(..4096)
                    && let Ok(bytes) = STANDARD.decode(prefix)
                    && let Some(dims) = dimensions(&bytes)
                {
                    return Some(dims);
                }
                dimensions(&self.bytes()?)
            }
            Self::File(path) => {
                let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
                allowed(reader.format())
                    .then(|| reader.into_dimensions().ok())
                    .flatten()
            }
        }
    }
}

const fn allowed(format: Option<ImageFormat>) -> bool {
    matches!(
        format,
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    )
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !allowed(reader.format()) {
        return None;
    }
    reader.into_dimensions().ok()
}

/// Pixels and source dimensions are independent of document text. A worker
/// only holds these references while preparing a frame.
#[derive(Debug, Default)]
pub struct ImageAssets {
    images: HashMap<String, (Asset, (u32, u32))>,
    pub has_fallback: bool,
}

impl ImageAssets {
    /// Classify each reference separately. A missing image, diagram or
    /// unsupported format must not disqualify its siblings from the worker.
    pub fn from_markdown(doc: &Document, base: &Path) -> Option<Arc<Self>> {
        let mut assets = Self::default();
        let base = if base.as_os_str().is_empty() {
            Path::new(".")
        } else {
            base
        };
        for image in doc.images() {
            if assets.images.contains_key(&image.src) {
                continue;
            }
            if let Some(asset) = Asset::new(&image.src, base)
                && let Some((w, h)) = asset.dimensions()
                && w > 0
                && h > 0
                && w.saturating_mul(h) <= MAX_PIXELS
            {
                assets.images.insert(image.src.clone(), (asset, (w, h)));
            } else {
                assets.has_fallback = true;
            }
        }
        (!assets.images.is_empty()).then(|| Arc::new(assets))
    }

    pub fn sizes(&self) -> impl Iterator<Item = (&String, (u32, u32))> {
        self.images.iter().map(|(key, (_, size))| (key, *size))
    }

    pub fn dimensions(&self, key: &str) -> Option<(u32, u32)> {
        self.images.get(key).map(|(_, size)| *size)
    }

    pub fn decode(&self, key: &str) -> Option<DynamicImage> {
        let (asset, size) = self.images.get(key)?;
        let bytes = asset.bytes()?;
        if dimensions(&bytes)? != *size {
            return None;
        }
        image::load_from_memory(&bytes).ok()
    }
}

#[derive(Debug, Default)]
pub struct Article {
    pub original: String,
    markdown: String,
    pub images: Arc<ImageAssets>,
    ids: Vec<Option<String>>,
    targets: Vec<String>,
    pub base: PathBuf,
}

impl Article {
    pub fn parse(path: &Path, source: &str) -> Option<Arc<Self>> {
        if source.len() > MAX_BYTES + 1024 {
            return None;
        }
        let html = standalone(source)?;
        let lower = html
            .get(..html.len().min(4096))
            .unwrap_or("")
            .to_ascii_lowercase();
        if html.len() <= 512 * 1024
            && !crate::html::is_page(html)
            && !lower.contains("<article")
            && !lower.contains("<main")
            && !lower.contains("<img")
        {
            return None;
        }
        let dom = Html::parse_document(html);
        let root = dom.root_element();
        // Keep compact, styled graphic fragments on the existing CSS renderer.
        if html.len() <= 512 * 1024
            && !root.descendent_elements().any(|e| {
                matches!(
                    e.value().name(),
                    "img" | "article" | "main" | "figure" | "a"
                )
            })
        {
            return None;
        }
        let base = origin(path).unwrap_or_else(|| {
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_owned()
        });
        let mut article = Self {
            base,
            ..Self::default()
        };
        article.walk(root, 0);
        if article.markdown.trim().is_empty() {
            return None;
        }
        source.clone_into(&mut article.original);
        Some(Arc::new(article))
    }

    pub fn layout(
        self: &Arc<Self>,
        width: u16,
        max: u16,
        heights: &HashMap<String, usize>,
    ) -> Document {
        let mut doc = super::parser::parse_article(&self.markdown, width, max, heights);
        doc.attach_article(self, &self.ids, &self.targets, heights);
        doc
    }

    fn text(&mut self, text: &str) {
        for ch in text.chars() {
            if ch.is_ascii_whitespace() {
                if !self.markdown.ends_with([' ', '\n']) {
                    self.markdown.push(' ');
                }
            } else if !ch.is_control() {
                if r"\`*_[]<>|#!~$".contains(ch) {
                    self.markdown.push('\\');
                }
                self.markdown.push(ch);
            }
        }
    }

    fn boundary(&mut self) {
        while self.markdown.ends_with(' ') {
            self.markdown.pop();
        }
        if !self.markdown.is_empty() && !self.markdown.ends_with("\n\n") {
            if !self.markdown.ends_with('\n') {
                self.markdown.push('\n');
            }
            self.markdown.push('\n');
        }
    }

    fn image(&mut self, element: ElementRef<'_>) {
        let Some(src) = element
            .attr("src")
            .filter(|src| !src.trim().is_empty())
            .or_else(|| element.attr("data-src"))
        else {
            return;
        };
        self.boundary();
        let caption = element
            .attr("title")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| element.attr("alt"))
            .unwrap_or_default()
            .trim();
        let caption = if element
            .ancestors()
            .filter_map(ElementRef::wrap)
            .find(|n| n.value().name() == "figure")
            .and_then(figure_caption)
            .is_some()
        {
            ""
        } else {
            caption
        };
        if let Some(asset) = Asset::new(src, &self.base)
            && let Some((w, h)) = asset.dimensions()
            && w > 0
            && h > 0
            && w.saturating_mul(h) <= MAX_PIXELS
        {
            let images = &mut Arc::get_mut(&mut self.images)
                .expect("article is still being built")
                .images;
            let key = format!("article://{}", images.len());
            images.insert(key.clone(), (asset, (w, h)));
            self.markdown.push_str("![");
            self.text(caption);
            let _ = write!(self.markdown, "]({key})");
        } else {
            self.text("图片不可用");
            if !caption.is_empty() {
                self.boundary();
                self.markdown.push('\u{e000}');
                self.text(caption);
            }
        }
        self.boundary();
    }

    fn children(&mut self, node: ElementRef<'_>, depth: usize) {
        for child in node.children() {
            if let Some(el) = ElementRef::wrap(child) {
                self.walk(el, depth + 1);
            } else if let Some(text) = child.value().as_text() {
                self.text(text);
            }
        }
    }

    // Keep each Markdown row on one line, including block and image labels.
    fn table_inline(&mut self, e: ElementRef<'_>, depth: usize) {
        if depth > 128 || !table_visible(&e) {
            return;
        }
        let tag = e.value().name();
        match tag {
            "img" => self.text(e.attr("alt").unwrap_or_default()),
            "br" | "p" | "div" | "td" | "th" | "table" => self.text(" "),
            _ => {}
        }
        let href = e
            .attr("href")
            .map(str::trim)
            .filter(|url| tag == "a" && valid_link(url));
        if href.is_some() {
            self.markdown.push('[');
        }
        let start = self.markdown.len();
        for child in e.children() {
            if let Some(el) = ElementRef::wrap(child) {
                self.table_inline(el, depth + 1);
            } else if let Some(text) = child.value().as_text() {
                self.text(text);
            }
        }
        if let Some(url) = href {
            if self.markdown[start..].trim().is_empty() {
                self.markdown.truncate(start);
                self.text(url);
            }
            let _ = write!(self.markdown, "](article-link:{})", self.targets.len());
            self.targets.push(url.to_owned());
        }
    }

    fn list(&mut self, list: ElementRef<'_>, depth: usize) {
        self.boundary();
        let ordered = list.value().name() == "ol";
        // CommonMark accepts up to nine digits in a list marker.
        let mut number = list
            .attr("start")
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&n| n < 1_000_000_000)
            .unwrap_or(1);
        for item in list.child_elements() {
            if item.value().name() != "li" {
                self.walk(item, depth + 1);
                continue;
            }
            // Render blocks first so a leading <p> cannot detach the marker.
            let outer = std::mem::take(&mut self.markdown);
            self.walk(item, depth + 1);
            let body = std::mem::replace(&mut self.markdown, outer);
            let mut lines = body.trim().lines();
            let Some(first) = lines.next() else {
                continue;
            };
            let marker = if ordered {
                let marker = format!("{number}. ");
                number = (number + 1).min(999_999_999);
                marker
            } else {
                "- ".to_owned()
            };
            let _ = writeln!(self.markdown, "{marker}{first}");
            let indent = " ".repeat(marker.len());
            for line in lines {
                if !line.is_empty() {
                    self.markdown.push_str(&indent);
                    self.markdown.push_str(line);
                }
                self.markdown.push('\n');
            }
        }
        self.boundary();
    }

    fn walk(&mut self, e: ElementRef<'_>, depth: usize) {
        if depth > 128 || e.attr("hidden").is_some() || e.attr("aria-hidden") == Some("true") {
            return;
        }
        let tag = e.value().name();
        match tag {
            "head" | "script" | "style" | "template" | "dialog" | "iframe" | "button"
            | "noscript" | "svg" => return,
            "ol" | "ul" => {
                self.list(e, depth);
                return;
            }
            "figure" => {
                self.boundary();
                self.children(e, depth);
                if let Some(caption) = figure_caption(e) {
                    self.boundary();
                    let start = self.markdown.len();
                    self.children(caption, depth + 1);
                    // Insert after walking so a nested <p> cannot split off the marker.
                    if self.markdown.len() > start {
                        self.markdown.insert(start, '\u{e000}');
                    }
                }
                self.boundary();
                return;
            }
            "figcaption"
                if e.parent()
                    .and_then(ElementRef::wrap)
                    .is_some_and(|p| p.value().name() == "figure") =>
            {
                return;
            }
            "img" => {
                self.image(e);
                return;
            }
            "br" => {
                self.boundary();
                return;
            }
            "pre" => {
                self.boundary();
                let literal = e.text().collect::<String>();
                let fence = "~".repeat(
                    3.max(
                        literal
                            .lines()
                            .map(|l| l.trim_start().bytes().take_while(|&c| c == b'~').count() + 1)
                            .max()
                            .unwrap_or(0),
                    ),
                );
                let _ = writeln!(self.markdown, "{fence}\n{literal}\n{fence}");
                self.boundary();
                return;
            }
            "table" => {
                self.boundary();
                let mut first = true;
                // HTML parsing inserts tbody for ungrouped rows. Nested tables
                // are flattened inside their owning cell, never emitted twice.
                for row in e
                    .child_elements()
                    .filter(|n| matches!(n.value().name(), "thead" | "tbody" | "tfoot"))
                    .filter(table_visible)
                    .flat_map(|group| group.child_elements().collect::<Vec<_>>())
                    .filter(|n| n.value().name() == "tr" && table_visible(n))
                {
                    let cells: Vec<_> = row
                        .child_elements()
                        .filter(|n| matches!(n.value().name(), "td" | "th"))
                        .collect();
                    if cells.is_empty() {
                        continue;
                    }
                    for cell in &cells {
                        self.markdown.push_str("| ");
                        self.table_inline(*cell, depth + 3);
                    }
                    self.markdown.push_str("|\n");
                    if first {
                        self.markdown.push_str(&"|---".repeat(cells.len()));
                        self.markdown.push_str("|\n");
                        first = false;
                    }
                }
                self.boundary();
                return;
            }
            "a" => {
                if let Some(url) = e.attr("href").map(str::trim).filter(|s| valid_link(s)) {
                    let img = e.descendent_elements().find(|n| n.value().name() == "img");
                    if let Some(el) = img {
                        self.image(el);
                    }
                    let label = e.text().collect::<String>();
                    self.markdown.push('[');
                    self.text(if label.trim().is_empty() {
                        img.and_then(|n| n.attr("alt"))
                            .filter(|s| !s.is_empty())
                            .unwrap_or(url)
                    } else {
                        label.trim()
                    });
                    let _ = write!(self.markdown, "](article-link:{})", self.targets.len());
                    self.targets.push(url.to_owned());
                    if e.ancestors()
                        .filter_map(ElementRef::wrap)
                        .any(|n| n.value().name() == "nav")
                    {
                        self.boundary();
                    }
                    return;
                }
            }
            _ => {}
        }
        let heading = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let block = heading
            || matches!(
                tag,
                "p" | "section"
                    | "article"
                    | "main"
                    | "div"
                    | "li"
                    | "header"
                    | "footer"
                    | "nav"
                    | "summary"
                    | "figcaption"
                    | "blockquote"
                    | "figure"
                    | "hr"
            );
        if block {
            self.boundary();
        }
        if heading {
            self.ids.push(e.attr("id").map(str::to_owned));
            self.markdown
                .push_str(&"#".repeat(usize::from(tag.as_bytes()[1] - b'0')));
            self.markdown.push(' ');
        }
        if tag == "li"
            && !e
                .parent()
                .and_then(ElementRef::wrap)
                .is_some_and(|parent| matches!(parent.value().name(), "ol" | "ul"))
        {
            self.markdown.push_str("- ");
        }
        let marker = match tag {
            "strong" | "b" => "**",
            "em" | "i" => "*",
            "code" => "`",
            "small" => " ",
            _ => "",
        };
        self.markdown.push_str(marker);
        self.children(e, depth);
        self.markdown.push_str(marker);
        if block {
            self.boundary();
        }
    }
}

fn table_visible(e: &ElementRef<'_>) -> bool {
    e.attr("hidden").is_none()
        && e.attr("aria-hidden") != Some("true")
        && !matches!(
            e.value().name(),
            "script" | "style" | "template" | "dialog" | "iframe" | "button" | "noscript" | "svg"
        )
}

fn figure_caption(figure: ElementRef<'_>) -> Option<ElementRef<'_>> {
    figure.child_elements().find(|e| {
        e.value().name() == "figcaption"
            && e.attr("hidden").is_none()
            && e.attr("aria-hidden") != Some("true")
            && e.text().any(|t| !t.trim().is_empty())
    })
}

fn valid_link(url: &str) -> bool {
    !url.is_empty()
        && url.len() <= 8192
        && !url.contains(char::is_control)
        && !url.starts_with("//")
        && (!url.contains(':') || url.starts_with("https://") || url.starts_with("http://"))
}

fn standalone(source: &str) -> Option<&str> {
    let source = source.trim();
    if crate::html::is_page(source) {
        return Some(source);
    }
    let (header, rest) = source.split_once('\n')?;
    let fence = header
        .trim_end()
        .strip_suffix("html")
        .or_else(|| header.trim_end().strip_suffix("htm"))?
        .trim_end();
    if fence.len() < 3 || !(fence.bytes().all(|c| c == b'~') || fence.bytes().all(|c| c == b'`')) {
        return None;
    }
    let html = rest.strip_suffix(fence)?.trim_end();
    (!html.lines().any(|l| l.trim() == fence)).then_some(html)
}

// Only the private Rex clipboard adapter can provide an alternate source directory.
fn origin(path: &Path) -> Option<PathBuf> {
    let cache =
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/rex-visual-preview-markless");
    if path.file_name()? != "answer.md" || path.parent()?.parent()? != cache {
        return None;
    }
    let base = PathBuf::from(std::fs::read_to_string(path.with_extension("origin")).ok()?);
    base.is_absolute().then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_article_lists_keep_numbering_and_navigation() {
        let html = r##"<!doctype html><main><nav><ol start="9">
            <li><p><a href="#a">开篇</a></p><ul><li>附注 A</li><li>附注 B</li></ul></li>
            <li hidden>忽略</li><li><a href="#b">结论</a><ul><li>补充</li></ul></li>
            </ol></nav><p>正文</p></main>"##;
        let article = Article::parse(Path::new("doc.html"), &crate::html::fence(html)).unwrap();
        let doc = article.layout(80, 80, &HashMap::new());
        let lines = (0..doc.line_count())
            .map(|i| doc.line_at(i).unwrap().content().trim_end())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(
            lines,
            [
                " 9. 开篇",
                "  • 附注 A",
                "  • 附注 B",
                "10. 结论",
                "  • 补充",
                "正文"
            ]
        );
        assert_eq!(doc.links().len(), 2);
        assert!(article.markdown.contains("- 附注 A\n   - 附注 B"));
    }

    #[test]
    fn table_links_keep_visible_labels_and_nested_rows_once() {
        let source = crate::html::fence(
            r#"<main><table><tr><th>Name</th></tr><tr><td>
            <a href="note.md"><b>A|B</b><script>secret</script></a>
            <a href="javascript:bad()">plain</a>
            <table><tr><td><a href="next.md">nested</a></td></tr></table>
            </td></tr></table></main>"#,
        );
        let article = Article::parse(Path::new("doc.html"), &source).unwrap();
        let doc = article.layout(80, 80, &HashMap::new());
        let urls: Vec<_> = doc.links().iter().map(|l| l.url.as_str()).collect();
        assert_eq!(urls, ["note.md", "next.md"]);
        let text = (0..doc.line_count())
            .map(|i| doc.line_at(i).unwrap().content())
            .collect::<String>();
        assert!(text.contains("A|B") && text.contains("plain"), "{text}");
        assert_eq!(text.matches("nested").count(), 1);
        assert!(!text.contains("secret"));
    }

    #[test]
    fn article_preserves_anchor_links_table_and_source() {
        let html = r##"<!doctype html><main><nav><a href="#sec">目录</a></nav>
            <h2 id="sec">第二节</h2><p>以前 <a href="./note%201.md">笔记</a> 之后</p>
            <table><tr><th>名称</th><th>数值</th></tr><tr><td>剩余</td><td>42</td></tr></table>
            <script>doNotRun()</script><a href="javascript:bad()">ignored</a>
            <img src="https://example.org/image.png" alt="外部图片"></main>"##;
        let source = crate::html::fence(html);
        let article = Article::parse(Path::new("doc.html"), &source).unwrap();
        let doc = article.layout(80, 80, &HashMap::new());
        assert_eq!(doc.source(), source);
        assert_eq!(
            doc.links()
                .iter()
                .map(|l| l.url.as_str())
                .collect::<Vec<_>>(),
            ["#sec", "./note%201.md"]
        );
        assert_eq!(
            doc.resolve_internal_anchor("sec"),
            Some(doc.headings()[0].line)
        );
        assert!(doc.images().is_empty());
        let text = (0..doc.line_count())
            .map(|i| doc.line_at(i).unwrap().content())
            .collect::<String>();
        for word in ["以前", "之后", "剩余", "42", "外部图片"] {
            assert!(text.contains(word), "{text}");
        }
        assert!(!text.contains("doNotRun"));
    }

    #[test]
    fn lazy_images_use_cached_dimensions_and_reject_remote_sources() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("local.png");
        image::RgbaImage::new(6, 3).save(&img).unwrap();
        let source = crate::html::fence(
            r#"<img loading="lazy" data-src="local.png">
            <img src=" " data-src="local.png">
            <img src="local.png" data-src="missing.png">
            <img data-src="https://example.org/remote.png" alt="remote">
            <img src="//example.org/image.png" data-src="local.png" alt="blocked">"#,
        );
        let article = Article::parse(&dir.path().join("index.html"), &source).unwrap();
        std::fs::remove_file(img).unwrap();
        assert_eq!(article.images.sizes().count(), 3);
        for (key, size) in article.images.sizes() {
            assert_eq!(size, (6, 3));
            assert_eq!(article.images.dimensions(key), Some(size));
        }
        assert_eq!(article.images.dimensions("unknown"), None);
        assert!(article.markdown.contains("remote"));
        assert!(article.markdown.contains("blocked"));
    }

    #[test]
    fn relative_images_stay_under_document_directory() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let img = sub.join("pic 1.png");
        image::RgbaImage::new(6, 3).save(&img).unwrap();
        std::fs::copy(&img, dir.path().join("outside.png")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("outside.png"), sub.join("escape.png")).unwrap();
        let source = crate::html::fence(
            r#"<p>text<img src="pic%201.png">after</p>
            <img src="../outside.png"><img src="escape.png"><img src="data:image/png;base64,broken">"#,
        );
        let article = Article::parse(&sub.join("index.html"), &source).unwrap();
        assert_eq!(article.images.sizes().count(), 1);
        assert_eq!(article.images.decode("article://0").unwrap().width(), 6);
        assert!(article.markdown.contains("after"));
    }

    #[test]
    fn figure_caption_is_below_image_and_never_duplicated() {
        let dir = tempfile::tempdir().unwrap();
        image::RgbaImage::new(10, 4)
            .save(dir.path().join("a.png"))
            .unwrap();
        let source = crate::html::fence(
            r#"<figure><figcaption><p>唯一<a href="note.md">图注</a></p></figcaption>
        <img src="a.png" alt="唯一图注"></figure><img src="a.png" alt="说明文字">
        <img src="a.png" title="图 [1] *星*" alt="忽略">
        <img src="a.png" alt=""><p>下一段</p>"#,
        );
        let article = Article::parse(&dir.path().join("index.html"), &source).unwrap();
        assert!(
            article
                .markdown
                .contains(r"![图 \[1\] \*星\*](article://2)")
        );
        let heights = article
            .images
            .sizes()
            .map(|(key, _)| (key.clone(), 4))
            .collect();
        for layout in [heights, HashMap::new()] {
            let doc = article.layout(80, 80, &layout);
            let lines: Vec<_> = (0..doc.line_count())
                .map(|i| doc.line_at(i).unwrap().content().trim())
                .collect();
            assert_eq!(doc.images().len(), 4);
            assert_eq!(doc.links().len(), 1);
            assert_eq!(doc.links()[0].url, "note.md");
            let caption_line = doc.images()[0].line_range.end;
            assert_eq!(&lines[caption_line..caption_line + 2], &["唯一图注", ""]);
            assert_eq!(doc.images()[1].line_range.start, caption_line + 2);
            assert_eq!(doc.links()[0].line, caption_line);
            let expected = ["唯一图注", "说明文字", "图 [1] *星*", "下一段"];
            for (image, caption) in doc.images().iter().zip(expected) {
                let after = &lines[image.line_range.end..];
                assert_eq!(after.iter().find(|s| !s.is_empty()), Some(&caption));
                assert_eq!(lines.concat().matches(caption).count(), 1);
            }
            assert!(!lines.contains(&"图片"));
            assert!(!lines.concat().contains("article://"));
            assert!(!lines.concat().contains('\u{e000}'));
        }
    }

    #[test]
    fn does_not_consume_mixed_markdown_or_graphic_snippets() {
        for source in [
            "# Intro\n~~~html\n<img src='a'>\n~~~",
            "~~~html\n<div>Hi</div>\n~~~",
            "~~~html\n<img>\n~~~\nnotes\n~~~html\n<img>\n~~~",
        ] {
            assert!(Article::parse(Path::new("answer.md"), source).is_none());
        }
    }
}
