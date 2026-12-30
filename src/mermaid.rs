//! Mermaid diagram rendering.
//!
//! Renders mermaid diagram source text to raster images using `mermaid-rs-renderer`
//! for SVG generation and `resvg` for rasterization.

use std::panic::{AssertUnwindSafe, catch_unwind};

use anyhow::Result;
use image::DynamicImage;

/// Render a mermaid diagram to an SVG string.
///
/// Generates SVG via `mermaid-rs-renderer` and fixes font-family quoting
/// so the result can be parsed by standard SVG tools.
///
/// # Errors
///
/// Returns an error if the mermaid source cannot be parsed.
pub fn render_to_svg(mermaid_source: &str) -> Result<String> {
    render_svg(mermaid_source, crate::reader_mode())
}

fn render_svg(mermaid_source: &str, reader: bool) -> Result<String> {
    let mut opts = mermaid_rs_renderer::RenderOptions::default();
    let theme = &mut opts.theme;
    if reader {
        // SVG pixels cannot inherit the ANSI palette. Use the Rex Alchemy colors directly.
        let background = "#1f222e";
        let panel = "#2b303f";
        let text = "#dfe3ed";
        let blue = "#82b4f5";
        let gold = "#e9cc75";
        let muted = "#9da5bf";
        let green = "#70d689";
        let cyan = "#74cde2";
        let pink = "#ec8ac7";
        let red = "#f48780";
        // Match the terminal's Latin face and Chinese fallback.
        theme.font_size = 14.0;
        theme.font_family =
            "JetBrainsMono Nerd Font Mono, JetBrainsMono NFM, PingFang SC, Hiragino Sans GB, Noto Sans CJK SC, Microsoft YaHei, Arial, sans-serif"
                .into();
        theme.background = background.into();
        theme.primary_color = panel.into();
        theme.secondary_color = "#374157".into();
        theme.tertiary_color = "#343044".into();
        theme.primary_text_color = text.into();
        theme.text_color = text.into();
        theme.primary_border_color = blue.into();
        theme.line_color = muted.into();
        theme.edge_label_background = background.into();
        theme.cluster_background = "#252937".into();
        theme.cluster_border = muted.into();
        theme.sequence_actor_fill = panel.into();
        theme.sequence_actor_border = blue.into();
        theme.sequence_actor_line = muted.into();
        theme.sequence_note_fill = "#413a2e".into();
        theme.sequence_note_border = gold.into();
        theme.sequence_activation_fill = "#294337".into();
        theme.sequence_activation_border = green.into();
        theme.pie_title_text_color = text.into();
        theme.pie_legend_text_color = text.into();
        theme.pie_section_text_color = background.into();
        theme.pie_stroke_color = background.into();
        theme.pie_outer_stroke_color = muted.into();
        theme.pie_colors = [
            blue, green, gold, pink, cyan, red, "#9dc5fa", "#89de9c", "#f6da8e", "#f5a3d4",
            "#95dded", "#f38a7f",
        ]
        .map(String::from);
        theme.git_colors = [blue, green, gold, pink, cyan, red, muted, text].map(String::from);
        theme.git_inv_colors = [background; 8].map(String::from);
        theme.git_branch_label_colors = [background; 8].map(String::from);
        theme.git_commit_label_color = text.into();
        theme.git_commit_label_background = panel.into();
        theme.git_tag_label_color = text.into();
        theme.git_tag_label_background = panel.into();
        theme.git_tag_label_border = gold.into();
    } else {
        theme.font_family = "Helvetica, Arial, sans-serif".into();
    }
    let svg = catch_unwind(AssertUnwindSafe(|| {
        mermaid_rs_renderer::render_with_options(mermaid_source, opts)
    }))
    .unwrap_or_else(|_| Err(anyhow::anyhow!("mermaid-rs-renderer panicked")))?;
    Ok(fix_svg_font_families(&svg))
}

/// Render a mermaid diagram to a raster image.
///
/// Uses `mermaid-rs-renderer` to generate SVG, then `resvg` to rasterize it.
/// The `target_width_px` controls the rasterization width so the SVG is
/// rendered at the final display resolution (no lossy upscaling).
///
/// # Errors
///
/// Returns an error if the mermaid source cannot be parsed or the SVG
/// cannot be rasterized.
pub fn render_to_image(mermaid_source: &str, target_width_px: u32) -> Result<DynamicImage> {
    let svg = render_to_svg(mermaid_source)?;
    crate::svg::rasterize_svg(&svg, target_width_px)
}

/// Fix unescaped double quotes inside font-family attributes.
///
/// `mermaid-rs-renderer` emits font-family values like:
///   `font-family="Inter, ... "Segoe UI", sans-serif"`
/// The inner `"Segoe UI"` breaks XML parsing. We replace inner double
/// quotes with single quotes so resvg can parse the SVG.
fn fix_svg_font_families(svg: &str) -> String {
    const MARKER: &str = "font-family=\"";
    let mut result = String::with_capacity(svg.len());
    let mut rest = svg;

    while let Some(pos) = rest.find(MARKER) {
        // Copy everything up to and including the opening quote.
        result.push_str(&rest[..pos + MARKER.len()]);
        rest = &rest[pos + MARKER.len()..];

        // Scan for the closing quote: a `"` followed by `>`, ` `, `/`, or end.
        let mut value = String::new();
        let mut end_offset = rest.len();
        for (i, ch) in rest.char_indices() {
            if ch == '"' {
                // Check what follows this quote.
                let after = rest.get(i + 1..i + 2).unwrap_or("");
                if after.is_empty()
                    || after.starts_with('>')
                    || after.starts_with(' ')
                    || after.starts_with('/')
                {
                    // Real closing quote.
                    result.push_str(&value.replace('"', "'"));
                    result.push('"');
                    end_offset = i + 1;
                    break;
                }
                // Inner quote — part of value.
                value.push('"');
            } else {
                value.push(ch);
            }
        }
        rest = &rest[end_offset..];
    }
    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fix_svg_font_families_replaces_inner_quotes() {
        let input = r#"<text font-family="Inter, "Segoe UI", sans-serif" font-size="14">"#;
        let fixed = fix_svg_font_families(input);
        assert_eq!(
            fixed,
            r#"<text font-family="Inter, 'Segoe UI', sans-serif" font-size="14">"#
        );
    }

    #[test]
    fn test_fix_svg_font_families_no_op_when_clean() {
        let input = r#"<text font-family="Inter, sans-serif" font-size="14">"#;
        let fixed = fix_svg_font_families(input);
        assert_eq!(fixed, input);
    }

    #[test]
    fn reader_renders_chinese_flowchart_with_alchemy_colors() {
        let source = "flowchart LR\n    A[输入] --> B[输出]";
        let svg = render_svg(source, true).unwrap();
        for expected in [
            "PingFang SC",
            "输入",
            "输出",
            "#1f222e",
            "#2b303f",
            "#82b4f5",
            "#dfe3ed",
        ] {
            assert!(svg.contains(expected), "missing {expected} in {svg}");
        }
        assert!(crate::svg::rasterize_svg(&svg, 800).is_ok());
        let classic = render_svg(source, false).unwrap();
        assert!(classic.contains("Helvetica, Arial, sans-serif"));
        assert!(!classic.contains("PingFang SC"));
    }

    #[test]
    fn reader_sequence_diagrams_use_dark_notes_and_actors() {
        let svg = render_svg(
            "sequenceDiagram\n    Alice->>Bob: 你好\n    Note right of Bob: 收到",
            true,
        )
        .unwrap();
        for expected in ["#2b303f", "#413a2e", "#e9cc75", "收到"] {
            assert!(svg.contains(expected), "missing {expected} in {svg}");
        }
    }

    #[test]
    fn test_render_to_svg_returns_valid_svg() {
        let source = "flowchart LR\n    A[Start] --> B[End]";
        let svg = render_to_svg(source).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn test_render_to_svg_uses_universal_fonts() {
        let source = "flowchart LR\n    A[Start] --> B[End]";
        let svg = render_to_svg(source).unwrap();
        // Should not require Inter (not installed everywhere).
        assert!(
            !svg.contains("font-family=\"Inter"),
            "SVG should not use Inter as primary font"
        );
    }

    #[test]
    fn test_render_to_svg_does_not_panic_for_invalid_input() {
        // Verifies that catch_unwind prevents a crash on bad input.
        // The library may return Ok (best-effort SVG) or Err — we don't
        // assert either way because the important property is "no panic".
        let _result = render_to_svg("this is not valid mermaid at all }{}{}{");
    }

    #[test]
    fn test_render_flowchart_to_image() {
        let source = "flowchart LR\n    A[Start] --> B[End]";
        let img = render_to_image(source, 1200).unwrap();
        assert_eq!(img.width(), 1200);
        assert!(img.height() > 0);
    }

    #[test]
    fn test_render_sequence_diagram_to_image() {
        let source = "sequenceDiagram\n    Alice->>Bob: Hello\n    Bob-->>Alice: Hi";
        let img = render_to_image(source, 1200).unwrap();
        assert_eq!(img.width(), 1200);
        assert!(img.height() > 0);
    }
}
