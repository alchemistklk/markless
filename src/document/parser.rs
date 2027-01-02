//! Markdown parsing with comrak.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use anyhow::Result;
use comrak::nodes::{AstNode, NodeValue, TableAlignment};
use comrak::{Arena, Options, parse_document};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::types::{
    CodeBlockRef, Document, HeadingRef, ImageRef, InlineSpan, InlineStyle, LineType, LinkRef,
    ParsedDocument, RenderedLine,
};

/// Options controlling how diagrams and math expressions are rendered.
pub struct DiagramRenderOpts<'a> {
    /// Show static HTML in graphics-capable reader panes.
    pub html_as_images: bool,
    /// Render mermaid code blocks as image placeholders.
    pub mermaid_as_images: bool,
    /// Mermaid sources that failed to render (fall back to code blocks).
    pub failed_mermaid_srcs: &'a HashSet<String>,
    /// Render display math as image placeholders.
    pub math_as_images: bool,
    /// Math sources that failed to render (fall back to text blocks).
    pub failed_math_srcs: &'a HashSet<String>,
    /// Disable inline (Unicode) math, rendering as images instead.
    pub no_inline_math: bool,
}

impl Default for DiagramRenderOpts<'_> {
    fn default() -> Self {
        Self {
            html_as_images: false,
            mermaid_as_images: false,
            failed_mermaid_srcs: &EMPTY_HASH_SET,
            math_as_images: false,
            failed_math_srcs: &EMPTY_HASH_SET,
            no_inline_math: false,
        }
    }
}

static EMPTY_HASH_SET: std::sync::LazyLock<HashSet<String>> =
    std::sync::LazyLock::new(HashSet::new);

/// Parse markdown source into a Document.
///
/// # Example
///
/// ```
/// use markless::document::Document;
///
/// let doc = Document::parse("# Hello\n\nWorld").unwrap();
/// assert!(doc.line_count() >= 3); // heading + empty + paragraph + trailing empty
/// ```
impl Document {
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse(source: &str) -> Result<Self> {
        parse(source)
    }

    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_layout(source: &str, width: u16) -> Result<Self> {
        parse_with_layout(source, width, &HashMap::new())
    }

    /// Parse with separate widths for prose wrapping and the document's
    /// maximum width.
    ///
    /// `wrap_width` controls where prose is word-wrapped. `max_width` is the
    /// usable terminal area and is used as the upper bound for elements that
    /// don't word-wrap (code blocks, tables). This split lets users set a
    /// narrow `--wrap-width` for prose without truncating code blocks below
    /// the terminal width.
    ///
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_widths(source: &str, wrap_width: u16, max_width: u16) -> Result<Self> {
        Ok(parse_with_all_options_internal(
            source,
            wrap_width,
            max_width,
            &HashMap::new(),
            &DiagramRenderOpts::default(),
        ))
    }

    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_image_heights(
        source: &str,
        image_heights: &HashMap<String, usize>,
    ) -> Result<Self> {
        parse_with_image_heights(source, image_heights)
    }

    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_layout_and_image_heights(
        source: &str,
        width: u16,
        image_heights: &HashMap<String, usize>,
    ) -> Result<Self> {
        parse_with_layout(source, width, image_heights)
    }

    /// Parse markdown, rendering mermaid/math code blocks as image placeholders.
    ///
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_mermaid_images(source: &str, width: u16) -> Result<Self> {
        Self::parse_with_all_options_and_failures(
            source,
            width,
            &HashMap::new(),
            &DiagramRenderOpts {
                mermaid_as_images: true,
                math_as_images: true,
                ..DiagramRenderOpts::default()
            },
        )
    }

    /// Parse with all options: layout width, image heights, and mermaid-as-images flag.
    ///
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_all_options(
        source: &str,
        width: u16,
        image_heights: &HashMap<String, usize>,
        mermaid_as_images: bool,
    ) -> Result<Self> {
        Self::parse_with_all_options_and_failures(
            source,
            width,
            image_heights,
            &DiagramRenderOpts {
                mermaid_as_images,
                math_as_images: mermaid_as_images, // mirrors mermaid
                ..DiagramRenderOpts::default()
            },
        )
    }

    /// Parse with all options plus sets of sources that failed to render.
    ///
    /// Sources in `failed_mermaid_srcs` / `failed_math_srcs` will be rendered
    /// as code/text blocks even when the as-images flag is true.
    ///
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_all_options_and_failures(
        source: &str,
        width: u16,
        image_heights: &HashMap<String, usize>,
        diagram_opts: &DiagramRenderOpts<'_>,
    ) -> Result<Self> {
        Ok(parse_with_all_options(
            source,
            width,
            image_heights,
            diagram_opts,
        ))
    }

    /// Like [`parse_with_all_options_and_failures`] but with separate widths
    /// for prose wrapping and the document maximum width.
    ///
    /// `wrap_width` controls where prose word-wraps. `max_width` is the upper
    /// bound for elements that don't word-wrap (code blocks, tables). When
    /// `--wrap-width` is set, callers should pass it as `wrap_width` and the
    /// full terminal area as `max_width` so code blocks aren't clipped below
    /// what the terminal could show.
    ///
    /// # Errors
    /// Returns an error if markdown parsing fails.
    pub fn parse_with_all_options_widths(
        source: &str,
        wrap_width: u16,
        max_width: u16,
        image_heights: &HashMap<String, usize>,
        diagram_opts: &DiagramRenderOpts<'_>,
    ) -> Result<Self> {
        Ok(parse_with_all_options_internal(
            source,
            wrap_width,
            max_width,
            image_heights,
            diagram_opts,
        ))
    }
}

/// Parse markdown source into a `Document`.
///
/// # Errors
/// Returns an error if markdown parsing fails.
pub fn parse(source: &str) -> Result<Document> {
    parse_with_layout(source, 80, &HashMap::new())
}

/// Parse markdown with known image heights (in terminal rows).
///
/// # Errors
/// Returns an error if markdown parsing fails.
pub fn parse_with_image_heights<S: BuildHasher>(
    source: &str,
    image_heights: &HashMap<String, usize, S>,
) -> Result<Document> {
    parse_with_layout(source, 80, image_heights)
}

/// Parse markdown with layout width and image heights.
///
/// # Errors
/// Returns an error if markdown parsing fails.
pub fn parse_with_layout<S: BuildHasher>(
    source: &str,
    width: u16,
    image_heights: &HashMap<String, usize, S>,
) -> Result<Document> {
    Ok(parse_with_all_options_internal(
        source,
        width,
        width,
        image_heights,
        &DiagramRenderOpts::default(),
    ))
}

/// Parse markdown with all options including mermaid/math-as-images flags.
fn parse_with_all_options(
    source: &str,
    width: u16,
    image_heights: &HashMap<String, usize>,
    opts: &DiagramRenderOpts<'_>,
) -> Document {
    parse_with_all_options_internal(source, width, width, image_heights, opts)
}

/// Internal parse implementation that accepts any `BuildHasher` for image heights.
///
/// `wrap_width` controls where prose is word-wrapped. `max_width` is the
/// upper bound for elements that don't word-wrap (code blocks, tables);
/// it usually equals the available terminal width.
fn parse_with_all_options_internal<S: BuildHasher>(
    source: &str,
    wrap_width: u16,
    max_width: u16,
    image_heights: &HashMap<String, usize, S>,
    opts: &DiagramRenderOpts<'_>,
) -> Document {
    parse_input(source, wrap_width, max_width, image_heights, opts, false)
}

pub(super) fn parse_article(
    source: &str,
    wrap_width: u16,
    max_width: u16,
    image_heights: &HashMap<String, usize>,
) -> Document {
    parse_input(
        source,
        wrap_width,
        max_width,
        image_heights,
        &DiagramRenderOpts::default(),
        true,
    )
}

fn parse_input<S: BuildHasher>(
    source: &str,
    wrap_width: u16,
    max_width: u16,
    image_heights: &HashMap<String, usize, S>,
    opts: &DiagramRenderOpts<'_>,
    article: bool,
) -> Document {
    let arena = Arena::new();
    let options = create_options();
    let wrapped;
    let input = if (opts.html_as_images || crate::reader_mode()) && crate::html::is_page(source) {
        wrapped = crate::html::fence(source);
        &wrapped
    } else {
        source
    };
    let root = parse_document(&arena, input, &options);

    let wrap_width = wrap_width.max(1) as usize;
    let code_block_max_width = (max_width.max(1) as usize).max(wrap_width);
    let mut ctx = ParseContext {
        article,
        lines: Vec::new(),
        headings: Vec::new(),
        images: Vec::new(),
        link_refs: Vec::new(),
        footnotes: HashMap::new(),
        code_blocks: Vec::new(),
        html_sources: HashMap::new(),
        html_as_images: opts.html_as_images,
        mermaid_sources: HashMap::new(),
        math_sources: HashMap::new(),
        image_heights,
        wrap_width,
        code_block_max_width,
        mermaid_as_images: opts.mermaid_as_images,
        failed_mermaid_srcs: opts.failed_mermaid_srcs,
        math_as_images: opts.math_as_images && !crate::reader_mode(),
        failed_math_srcs: opts.failed_math_srcs,
        no_inline_math: opts.no_inline_math,
    };
    process_node(root, &mut ctx, 0, None);

    Document::from_parsed(
        source.to_string(),
        ParsedDocument {
            lines: ctx.lines,
            headings: ctx.headings,
            images: ctx.images,
            links: ctx.link_refs,
            footnotes: ctx.footnotes,
            code_blocks: ctx.code_blocks,
            html_sources: ctx.html_sources,
            mermaid_sources: ctx.mermaid_sources,
            math_sources: ctx.math_sources,
        },
    )
}

fn create_options() -> Options {
    let mut options = Options::default();

    // Enable GFM extensions
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options.extension.footnotes = true;
    options.extension.superscript = true;
    options.extension.subscript = true;

    // Enable other useful extensions
    options.extension.header_ids = Some(String::new());
    options.extension.description_lists = true;

    // Enable LaTeX math ($...$, $$...$$, and $`...`$)
    options.extension.math_dollars = true;
    options.extension.math_code = true;

    // Parse YAML front matter (---\n...\n---) as a FrontMatter node instead of
    // a thematic break followed by paragraph text. Issue #51.
    options.extension.front_matter_delimiter = Some("---".to_string());

    options
}

/// Mutable context threaded through recursive node processing.
struct ParseContext<'h, S: BuildHasher = std::collections::hash_map::RandomState> {
    article: bool,
    lines: Vec<RenderedLine>,
    headings: Vec<HeadingRef>,
    images: Vec<ImageRef>,
    link_refs: Vec<LinkRef>,
    footnotes: HashMap<String, usize>,
    code_blocks: Vec<CodeBlockRef>,
    html_sources: HashMap<String, String>,
    html_as_images: bool,
    mermaid_sources: HashMap<String, String>,
    math_sources: HashMap<String, String>,
    image_heights: &'h HashMap<String, usize, S>,
    wrap_width: usize,
    code_block_max_width: usize,
    mermaid_as_images: bool,
    failed_mermaid_srcs: &'h HashSet<String>,
    math_as_images: bool,
    failed_math_srcs: &'h HashSet<String>,
    no_inline_math: bool,
}

fn html_block<S: BuildHasher>(ctx: &mut ParseContext<'_, S>, source: &str) -> bool {
    let key = format!("html://{}", ctx.html_sources.len());
    ctx.html_sources.insert(key.clone(), source.to_owned());
    if !ctx.html_as_images || ctx.failed_mermaid_srcs.contains(source) {
        return false;
    }
    if crate::html::requires_runtime(source) {
        ctx.lines.push(RenderedLine::new(
            "静态预览，不运行脚本或视频 · v 源码".to_owned(),
            LineType::Image,
        ));
    }
    let start = ctx.lines.len();
    let height = ctx.image_heights.get(&key).copied().unwrap_or(1).max(1);
    ctx.lines
        .extend((0..height).map(|_| RenderedLine::new(String::new(), LineType::Image)));
    ctx.images.push(ImageRef {
        alt: "HTML".into(),
        src: key,
        line_range: start..ctx.lines.len(),
    });
    ctx.lines
        .push(RenderedLine::new(String::new(), LineType::Empty));
    true
}

fn process_node<'a, S: BuildHasher>(
    node: &'a AstNode<'a>,
    ctx: &mut ParseContext<'_, S>,
    depth: usize,
    list_marker: Option<String>,
) {
    match &node.data.borrow().value {
        NodeValue::Document => {
            for child in node.children() {
                process_node(child, ctx, depth, list_marker.clone());
            }
        }

        NodeValue::Heading(heading) => {
            let text = extract_text(node);

            // Keep headings visually separated with two rows above.
            ensure_trailing_empty_lines(&mut ctx.lines, 2);
            let line_num = ctx.lines.len();

            ctx.headings.push(HeadingRef {
                level: heading.level,
                text: text.clone(),
                line: line_num,
                id: None, // TODO: Extract from header_ids
            });

            let link_start = ctx.link_refs.len();
            collect_inline_elements(node, line_num, &mut ctx.images, &mut ctx.link_refs);

            let line_type = LineType::Heading(heading.level);
            if crate::reader_mode() {
                let spans = collect_inline_spans(node);
                for row in wrap_spans(&spans, ctx.wrap_width, "", "") {
                    ctx.lines.push(RenderedLine::with_spans(
                        spans_to_string(&row),
                        line_type,
                        row,
                    ));
                }
                let extra = fixup_link_lines(
                    &mut ctx.link_refs[link_start..],
                    &ctx.lines[line_num..],
                    line_num,
                    0,
                );
                ctx.link_refs.extend(extra);
            } else {
                let prefix = "#".repeat(heading.level as usize);
                ctx.lines
                    .push(RenderedLine::new(format!("{prefix} {text}"), line_type));
            }
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::Paragraph => {
            if crate::reader_mode() && has_display_math(node) {
                emit_paragraph_with_math_blocks(node, ctx, "", "");
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
                return;
            }
            // Check if paragraph ends with display math ($$...$$).
            // This handles both standalone display math and paragraphs where
            // text precedes the $$ block (e.g. after a hard line break `\`).
            if let Some(literal) = extract_display_math_literal(node) {
                // If the paragraph has leading text before the math,
                // render that text first as a regular paragraph.
                if let Some(spans) = collect_spans_before_display_math(node) {
                    let wrapped = wrap_spans(&spans, ctx.wrap_width, "", "");
                    for line_spans in wrapped {
                        let content = spans_to_string(&line_spans);
                        ctx.lines.push(RenderedLine::with_spans(
                            content,
                            LineType::Paragraph,
                            line_spans,
                        ));
                    }
                }

                emit_display_math(&literal, ctx);
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
                return;
            }

            // Check if paragraph contains only an image (common case)
            let child_images = collect_paragraph_images(node);

            if child_images.is_empty() {
                // When no_inline_math is enabled, split paragraph at
                // inline math boundaries so each $...$ gets its own image.
                if ctx.no_inline_math && ctx.math_as_images && has_inline_math(node) {
                    emit_paragraph_with_math_blocks(node, ctx, "", "");
                } else {
                    // Regular paragraph text with inline styling and wrapping
                    let mut spans = collect_inline_spans(node);
                    let (line_type, width) = if ctx.article
                        && let Some(first) = spans.first_mut()
                        && let Some(text) = first.text().strip_prefix('\u{e000}')
                    {
                        if ctx
                            .lines
                            .last()
                            .is_some_and(|line| *line.line_type() == LineType::Empty)
                        {
                            ctx.lines.pop();
                        }
                        *first = InlineSpan::new(text.to_owned(), first.style());
                        (LineType::Caption, ctx.wrap_width.saturating_sub(2).max(1))
                    } else {
                        (LineType::Paragraph, ctx.wrap_width)
                    };
                    // Collect links with a placeholder line number (will be fixed up after wrapping)
                    let link_start = ctx.link_refs.len();
                    collect_inline_elements(node, 0, &mut ctx.images, &mut ctx.link_refs);

                    let base_line = ctx.lines.len();
                    let wrapped = wrap_spans(&spans, width, "", "");
                    for line_spans in wrapped {
                        let content = spans_to_string(&line_spans);
                        ctx.lines
                            .push(RenderedLine::with_spans(content, line_type, line_spans));
                    }

                    // Fix up link line numbers: find which wrapped line contains each link's text
                    let extra = fixup_link_lines(
                        &mut ctx.link_refs[link_start..],
                        &ctx.lines[base_line..],
                        base_line,
                        0,
                    );
                    ctx.link_refs.extend(extra);
                }
            } else if crate::reader_mode() && !ctx.article {
                emit_mixed_figures(node, ctx);
            } else {
                for (alt, src) in child_images {
                    emit_image(ctx, &src, &alt);
                }
            }
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::CodeBlock(code_block) => {
            let info = code_block.info.clone();
            let literal = code_block.literal.clone();
            let language = info.split_whitespace().next().filter(|s| !s.is_empty());

            if language.is_some_and(|lang| {
                lang.eq_ignore_ascii_case("html") || lang.eq_ignore_ascii_case("htm")
            }) && html_block(ctx, &literal)
            {
                return;
            }

            if crate::reader_mode()
                && language.is_some_and(|lang| {
                    lang.eq_ignore_ascii_case("mermaid") || lang.eq_ignore_ascii_case("mmd")
                })
            {
                ctx.lines
                    .extend(crate::native::diagram(&literal, ctx.wrap_width));
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
                return;
            }

            // Store mermaid diagram sources for optional image rendering.
            if language == Some("mermaid") {
                let trimmed_source = literal.trim_end().to_string();
                let key = format!("mermaid://{}", ctx.mermaid_sources.len());
                ctx.mermaid_sources
                    .insert(key.clone(), trimmed_source.clone());

                let source_failed = ctx.failed_mermaid_srcs.contains(&trimmed_source);
                if ctx.mermaid_as_images && !source_failed {
                    // Emit as an image placeholder instead of a code block.
                    let height_lines = ctx.image_heights.get(&key).copied().unwrap_or(1).max(1);
                    let has_caption = ctx.image_heights.contains_key(&key);
                    let start_line = ctx.lines.len();
                    let label = "[Image: mermaid diagram]".to_string();

                    if has_caption {
                        ctx.lines.push(RenderedLine::new(
                            "    mermaid diagram".to_string(),
                            LineType::Image,
                        ));
                    }

                    ctx.lines
                        .push(RenderedLine::new(label.clone(), LineType::Image));
                    ctx.link_refs.push(LinkRef {
                        text: label,
                        url: key.clone(),
                        line: start_line + usize::from(has_caption),
                    });

                    for _ in 1..height_lines {
                        ctx.lines
                            .push(RenderedLine::new(String::new(), LineType::Image));
                    }

                    let end_line = ctx.lines.len();
                    ctx.images.push(ImageRef {
                        alt: "mermaid diagram".to_string(),
                        src: key,
                        line_range: start_line + usize::from(has_caption)..end_line,
                    });
                    ctx.lines
                        .push(RenderedLine::new(String::new(), LineType::Empty));
                    // Skip the normal code block rendering below.
                    return;
                }
            }

            // Render ```math code blocks as math (image or text)
            if matches!(language, Some("math" | "latex" | "tex")) {
                emit_display_math(literal.trim_end(), ctx);
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
                return;
            }

            // Render CSV code blocks as tables instead of code blocks
            if language == Some("csv") {
                let csv_lines = render_csv_as_table(&literal, ctx.wrap_width);
                if !csv_lines.is_empty() {
                    ctx.lines.extend(csv_lines);
                    ctx.lines
                        .push(RenderedLine::new(String::new(), LineType::Empty));
                    return;
                }
                // Fall through to normal code block rendering if CSV parsing fails
            }
            emit_code_block(ctx, &literal, language);
        }

        NodeValue::FrontMatter(literal) => {
            // Strip the `---` delimiters and trailing blank line that comrak
            // includes in the FrontMatter literal so only the YAML body
            // appears inside the code frame.
            let body = strip_front_matter_delimiters(literal);
            emit_code_block(ctx, body, Some("yaml"));
        }

        NodeValue::List(list) => {
            let list_depth = depth + 1;
            let start = list.start;
            let delimiter = match list.delimiter {
                comrak::nodes::ListDelimType::Paren => ')',
                comrak::nodes::ListDelimType::Period => '.',
            };
            let list_len = node.children().count();
            let max_number = start + list_len.saturating_sub(1);
            let number_width = max_number.to_string().len();

            for (index, child) in node.children().enumerate() {
                let base_marker = match list.list_type {
                    comrak::nodes::ListType::Bullet => "•".to_string(),
                    comrak::nodes::ListType::Ordered => {
                        let number = start + index;
                        format!("{number:>number_width$}{delimiter}")
                    }
                };
                let marker = format!("{base_marker} ");
                process_node(child, ctx, list_depth, Some(marker));
            }
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::TaskItem(symbol) => {
            let indent = "  ".repeat(depth.saturating_sub(1));
            let task_marker = if symbol.is_some() { "✓" } else { "□" };
            let marker = format!("{task_marker} ");
            let prefix_first = format!("{indent}{marker}");
            let prefix_next = format!("{}{}", indent, " ".repeat(marker.len()));

            let spans = collect_inline_spans(node);
            let link_start = ctx.link_refs.len();
            collect_inline_elements(node, 0, &mut ctx.images, &mut ctx.link_refs);
            let base_line = ctx.lines.len();
            let wrapped = wrap_spans(&spans, ctx.wrap_width, &prefix_first, &prefix_next);
            for line_spans in wrapped {
                let content = spans_to_string(&line_spans);
                ctx.lines.push(RenderedLine::with_spans(
                    content,
                    LineType::ListItem(depth),
                    line_spans,
                ));
            }
            let extra = fixup_link_lines(
                &mut ctx.link_refs[link_start..],
                &ctx.lines[base_line..],
                base_line,
                prefix_next.len(),
            );
            ctx.link_refs.extend(extra);

            for child in node.children() {
                if matches!(child.data.borrow().value, NodeValue::List(_)) {
                    process_node(child, ctx, depth, None);
                }
            }
        }

        NodeValue::Item(_) => {
            let indent = "  ".repeat(depth.saturating_sub(1));
            let base_marker = list_marker.unwrap_or_else(|| "- ".to_string());
            let task_marker = find_task_marker(node);
            let marker = task_marker.map_or(base_marker, |tm| format!("{tm} "));
            let prefix_first = format!("{indent}{marker}");
            let prefix_next = format!("{}{}", indent, " ".repeat(marker.len()));
            let mut rendered_any = false;
            let mut rendered_paragraphs = 0usize;

            for child in node.children() {
                match &child.data.borrow().value {
                    NodeValue::Paragraph | NodeValue::TaskItem(_) => {
                        // Check for display math ($$...$$) inside list paragraphs
                        if !crate::reader_mode()
                            && let Some(literal) = extract_display_math_literal(child)
                        {
                            // Render any text before the math as a list item line
                            if let Some(spans) = collect_spans_before_display_math(child) {
                                let prefix = if rendered_any {
                                    &prefix_next
                                } else {
                                    &prefix_first
                                };
                                let wrapped =
                                    wrap_spans(&spans, ctx.wrap_width, prefix, &prefix_next);
                                for line_spans in wrapped {
                                    let content = spans_to_string(&line_spans);
                                    ctx.lines.push(RenderedLine::with_spans(
                                        content,
                                        LineType::ListItem(depth),
                                        line_spans,
                                    ));
                                }
                            }
                            emit_display_math(&literal, ctx);
                            ctx.lines
                                .push(RenderedLine::new(String::new(), LineType::Empty));
                            rendered_any = true;
                            rendered_paragraphs += 1;
                            continue;
                        }

                        if rendered_paragraphs > 0 {
                            ctx.lines
                                .push(RenderedLine::new(String::new(), LineType::ListItem(depth)));
                        }
                        let prefix = if rendered_any {
                            &prefix_next
                        } else {
                            &prefix_first
                        };
                        if (ctx.no_inline_math && ctx.math_as_images && has_inline_math(child))
                            || (crate::reader_mode() && has_display_math(child))
                        {
                            emit_paragraph_with_math_blocks(child, ctx, prefix, &prefix_next);
                        } else {
                            let spans = collect_inline_spans(child);
                            let link_start = ctx.link_refs.len();
                            collect_inline_elements(child, 0, &mut ctx.images, &mut ctx.link_refs);
                            let base_line = ctx.lines.len();
                            let wrapped = wrap_spans(&spans, ctx.wrap_width, prefix, &prefix_next);

                            for line_spans in wrapped {
                                let content = spans_to_string(&line_spans);
                                ctx.lines.push(RenderedLine::with_spans(
                                    content,
                                    LineType::ListItem(depth),
                                    line_spans,
                                ));
                            }
                            let extra = fixup_link_lines(
                                &mut ctx.link_refs[link_start..],
                                &ctx.lines[base_line..],
                                base_line,
                                prefix_next.len(),
                            );
                            ctx.link_refs.extend(extra);
                        }
                        rendered_any = true;
                        rendered_paragraphs += 1;
                    }
                    _ => {
                        process_node(child, ctx, depth, None);
                    }
                }
            }

            if !rendered_any {
                let spans = collect_inline_spans(node);
                let link_start = ctx.link_refs.len();
                collect_inline_elements(node, 0, &mut ctx.images, &mut ctx.link_refs);
                let base_line = ctx.lines.len();
                let wrapped = wrap_spans(&spans, ctx.wrap_width, &prefix_first, &prefix_next);
                for line_spans in wrapped {
                    let content = spans_to_string(&line_spans);
                    ctx.lines.push(RenderedLine::with_spans(
                        content,
                        LineType::ListItem(depth),
                        line_spans,
                    ));
                }
                let extra = fixup_link_lines(
                    &mut ctx.link_refs[link_start..],
                    &ctx.lines[base_line..],
                    base_line,
                    prefix_next.len(),
                );
                ctx.link_refs.extend(extra);
            }
        }

        NodeValue::BlockQuote => {
            render_blockquote(
                node,
                &mut ctx.lines,
                &mut ctx.link_refs,
                &mut ctx.images,
                ctx.wrap_width,
                1,
            );
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::ThematicBreak => {
            ctx.lines.push(RenderedLine::new(
                "─────".to_string(),
                LineType::HorizontalRule,
            ));
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::Table(_) => {
            let base_line = ctx.lines.len();
            let link_start = ctx.link_refs.len();
            let table_lines =
                render_table(node, ctx.wrap_width, &mut ctx.link_refs, &mut ctx.images);
            ctx.lines.extend(table_lines);
            // Fix up link lines relative to where the table was placed
            for link in &mut ctx.link_refs[link_start..] {
                link.line += base_line;
            }
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::FootnoteDefinition(def) => {
            let line_num = ctx.lines.len();
            ctx.footnotes.insert(def.name.clone(), line_num);
            let label = format!("{} ", render_footnote_reference(&def.name));
            let continuation = " ".repeat(label.len());
            let spans = collect_inline_spans(node);
            let link_start = ctx.link_refs.len();
            collect_inline_elements(node, 0, &mut ctx.images, &mut ctx.link_refs);
            let base_line = ctx.lines.len();
            let wrapped = wrap_spans(&spans, ctx.wrap_width, &label, &continuation);
            if wrapped.is_empty() {
                ctx.lines
                    .push(RenderedLine::new(label, LineType::Paragraph));
            } else {
                for line_spans in wrapped {
                    let content = spans_to_string(&line_spans);
                    ctx.lines.push(RenderedLine::with_spans(
                        content,
                        LineType::Paragraph,
                        line_spans,
                    ));
                }
            }
            let extra = fixup_link_lines(
                &mut ctx.link_refs[link_start..],
                &ctx.lines[base_line..],
                base_line,
                continuation.len(),
            );
            ctx.link_refs.extend(extra);
            ctx.lines
                .push(RenderedLine::new(String::new(), LineType::Empty));
        }

        NodeValue::Image(image) => {
            emit_image(ctx, &image.url, &extract_text(node));
        }

        NodeValue::HtmlBlock(html_block) => {
            let raw = html_block.literal.trim();
            if (ctx.html_as_images || crate::reader_mode())
                && !raw.starts_with("<!--")
                && !raw.starts_with("<img ")
            {
                if !self::html_block(ctx, raw) {
                    ctx.lines.extend(
                        raw.lines()
                            .map(|line| RenderedLine::new(line.to_owned(), LineType::CodeBlock)),
                    );
                }
                return;
            }
            for (src, alt) in extract_html_images(&html_block.literal) {
                emit_image(ctx, &src, &alt);
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
            }
        }

        NodeValue::HtmlInline(html) => {
            for (src, alt) in extract_html_images(html) {
                emit_image(ctx, &src, &alt);
                ctx.lines
                    .push(RenderedLine::new(String::new(), LineType::Empty));
            }
            // Also process children (nested inline HTML may wrap content)
            for child in node.children() {
                process_node(child, ctx, depth, list_marker.clone());
            }
        }

        _ => {
            // Process children for unhandled nodes
            for child in node.children() {
                process_node(child, ctx, depth, list_marker.clone());
            }
        }
    }
}

/// Extract a display math literal from a paragraph containing `$$...$$`.
///
/// Returns `Some(literal)` if the paragraph's **last** child (ignoring
/// trailing soft/line breaks) is a display-math node.  This handles both
/// the simple case (`$$math$$` alone) and paragraphs where text precedes
/// the display block (e.g. after a hard line break `\`).
/// Collect inline spans from children that precede a display math block.
///
/// Returns `None` if there is no non-whitespace text before the display math.
fn collect_spans_before_display_math<'a>(node: &'a AstNode<'a>) -> Option<Vec<InlineSpan>> {
    let has_leading_text = node.children().any(|c| {
        let d = c.data.borrow();
        !matches!(d.value, NodeValue::Math(ref m) if m.display_math)
            && !matches!(d.value, NodeValue::SoftBreak | NodeValue::LineBreak)
    });
    if !has_leading_text {
        return None;
    }
    let mut spans = Vec::new();
    for child in node.children() {
        let d = child.data.borrow();
        if matches!(&d.value, NodeValue::Math(m) if m.display_math) {
            break;
        }
        drop(d);
        collect_inline_spans_recursive(child, InlineStyle::default(), &mut spans);
    }
    // Drop trailing whitespace spans
    while spans.last().is_some_and(|s| s.text().trim().is_empty()) {
        spans.pop();
    }
    if spans.is_empty() { None } else { Some(spans) }
}

fn extract_display_math_literal<'a>(node: &'a AstNode<'a>) -> Option<String> {
    // Collect children so we can iterate in reverse.
    let children: Vec<_> = node.children().collect();
    for child in children.iter().rev() {
        let data = child.data.borrow();
        match &data.value {
            NodeValue::Math(math) if math.display_math => {
                return Some(math.literal.clone());
            }
            NodeValue::SoftBreak | NodeValue::LineBreak => {}
            _ => return None,
        }
    }
    None
}

/// Emit a framed code block with the given literal text and language label.
///
/// Shared between fenced code blocks and YAML front matter. The frame has a
/// `language` label in the top border, `│ … │` body lines, and lazy syntax
/// highlighting is registered against `ctx.code_blocks`.
fn emit_code_block<S: BuildHasher>(
    ctx: &mut ParseContext<'_, S>,
    literal: &str,
    language: Option<&str>,
) {
    const CODE_RIGHT_PADDING: usize = 3;

    // When the longest line doesn't fit, clip to `max_width - 2` so visible
    // content extends to the edge of the screen. The 5 trailing frame chars
    // (3 padding + space + `│`) get clipped by the terminal — the missing
    // right `│` is the visual cue that the line was truncated. Reserving
    // more room (e.g. `- 4`) just leaves dead whitespace before the clipped
    // border.
    let content_width = literal
        .lines()
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or(0)
        .min(ctx.code_block_max_width.saturating_sub(2).max(1));
    let title = language.unwrap_or("code");
    let label = format!(" {title} ");
    let frame_inner_width = content_width + 2 + CODE_RIGHT_PADDING;
    let top_label_width = frame_inner_width.min(UnicodeWidthStr::width(label.as_str()));
    let visible_label: String = label.chars().take(top_label_width).collect();
    let top = format!(
        "┌{}{}┐",
        visible_label,
        "─".repeat(
            frame_inner_width.saturating_sub(UnicodeWidthStr::width(visible_label.as_str()))
        )
    );
    ctx.lines.push(RenderedLine::new(top, LineType::CodeBlock));

    let body_start = ctx.lines.len();
    let raw_lines: Vec<String> = literal.lines().map(ToString::to_string).collect();
    for raw_line in &raw_lines {
        let plain_style = InlineStyle {
            code: true,
            ..InlineStyle::default()
        };
        let spans = vec![InlineSpan::new(raw_line.clone(), plain_style)];
        let trimmed_spans = truncate_spans(&spans, content_width);
        let trimmed_len = UnicodeWidthStr::width(spans_to_string(&trimmed_spans).as_str());
        let padding = " ".repeat(content_width.saturating_sub(trimmed_len) + CODE_RIGHT_PADDING);

        let mut line_spans = Vec::new();
        line_spans.push(InlineSpan::new("│ ".to_string(), InlineStyle::default()));
        line_spans.extend(trimmed_spans);
        line_spans.push(InlineSpan::new(
            format!("{padding} │"),
            InlineStyle::default(),
        ));
        let content = spans_to_string(&line_spans);
        ctx.lines.push(RenderedLine::with_spans(
            content,
            LineType::CodeBlock,
            line_spans,
        ));
    }
    let body_end = ctx.lines.len();

    ctx.code_blocks.push(CodeBlockRef {
        line_range: body_start..body_end,
        language: language.map(ToString::to_string),
        raw_lines,
        highlighted: false,
        content_width,
        right_padding: CODE_RIGHT_PADDING,
    });

    ctx.lines.push(RenderedLine::new(
        format!("└{}┘", "─".repeat(frame_inner_width)),
        LineType::CodeBlock,
    ));
    ctx.lines
        .push(RenderedLine::new(String::new(), LineType::Empty));
}

/// Strip the leading and trailing `---` delimiter lines (and trailing blank
/// line) that comrak includes in the front-matter literal, leaving only the
/// YAML body.
fn strip_front_matter_delimiters(literal: &str) -> &str {
    let after_first = literal
        .strip_prefix("---\r\n")
        .or_else(|| literal.strip_prefix("---\n"))
        .unwrap_or(literal);
    // Find the closing `\n---\r?\n` and take everything before it.
    let closing = after_first
        .rfind("\n---\r\n")
        .map(|i| (i, "\n---\r\n".len()))
        .or_else(|| after_first.rfind("\n---\n").map(|i| (i, "\n---\n".len())))
        .or_else(|| after_first.rfind("\n---").map(|i| (i, "\n---".len())));
    let body = match closing {
        Some((idx, _)) => &after_first[..idx],
        None => after_first,
    };
    body.trim_end_matches(['\n', '\r'])
}

fn emit_display_math<S: BuildHasher>(literal: &str, ctx: &mut ParseContext<'_, S>) {
    if crate::reader_mode() {
        ctx.lines
            .extend(crate::native::equation(literal, ctx.wrap_width));
        return;
    }
    if ctx.math_as_images && !ctx.failed_math_srcs.contains(literal) {
        emit_math_image_placeholder(literal, ctx);
    } else {
        emit_math_text_block(literal, ctx);
    }
    if !ctx.math_sources.values().any(|v| v == literal.trim_end()) {
        let key = format!("math://{}", ctx.math_sources.len());
        ctx.math_sources.insert(key, literal.trim_end().to_string());
    }
}

/// Emit a display math block as a framed text block with Unicode approximation.
fn emit_math_text_block<S: BuildHasher>(literal: &str, ctx: &mut ParseContext<'_, S>) {
    let unicode = crate::math::latex_to_unicode(literal);
    let lines: Vec<&str> = unicode.lines().collect();
    let max_width = lines
        .iter()
        .map(|l| unicode_width::UnicodeWidthStr::width(*l))
        .max()
        .unwrap_or(0);
    let frame_width = max_width + 2; // 1 space padding on each side
    let label = " math ";
    let label_width = unicode_width::UnicodeWidthStr::width(label).min(frame_width);
    let visible_label: String = label.chars().take(label_width).collect();
    let top = format!(
        "┌{}{}┐",
        visible_label,
        "─".repeat(
            frame_width.saturating_sub(unicode_width::UnicodeWidthStr::width(
                visible_label.as_str()
            ))
        )
    );
    ctx.lines.push(RenderedLine::new(top, LineType::Math));

    for line in &lines {
        let line_width = unicode_width::UnicodeWidthStr::width(*line);
        let padding = " ".repeat(max_width.saturating_sub(line_width));
        ctx.lines.push(RenderedLine::new(
            format!("│ {line}{padding} │"),
            LineType::Math,
        ));
    }

    ctx.lines.push(RenderedLine::new(
        format!("└{}┘", "─".repeat(frame_width)),
        LineType::Math,
    ));
}

/// Emit a display math block as an image placeholder (when images are supported).
fn emit_math_image_placeholder<S: BuildHasher>(literal: &str, ctx: &mut ParseContext<'_, S>) {
    let key = format!("math://{}", ctx.math_sources.len());
    ctx.math_sources
        .insert(key.clone(), literal.trim_end().to_string());

    let height_lines = ctx.image_heights.get(&key).copied().unwrap_or(1).max(1);
    let start_line = ctx.lines.len();
    let label = "[Image: math equation]".to_string();

    // No caption for math — "math equation" adds no useful info.
    ctx.lines
        .push(RenderedLine::new(label.clone(), LineType::Image));
    ctx.link_refs.push(LinkRef {
        text: label,
        url: key.clone(),
        line: start_line,
    });

    for _ in 1..height_lines {
        ctx.lines
            .push(RenderedLine::new(String::new(), LineType::Image));
    }

    let end_line = ctx.lines.len();
    ctx.images.push(ImageRef {
        alt: String::new(),
        src: key,
        line_range: start_line..end_line,
    });
}

/// Check if a paragraph node contains any non-display inline math ($...$).
fn has_inline_math<'a>(node: &'a AstNode<'a>) -> bool {
    for child in node.children() {
        let data = child.data.borrow();
        if matches!(&data.value, NodeValue::Math(m) if !m.display_math) {
            return true;
        }
    }
    false
}

fn has_display_math<'a>(node: &'a AstNode<'a>) -> bool {
    node.children()
        .any(|child| matches!(&child.data.borrow().value, NodeValue::Math(m) if m.display_math))
}

/// Split at display math in reader mode or at inline image boundaries in classic mode.
fn emit_paragraph_with_math_blocks<'a, S: BuildHasher>(
    node: &'a AstNode<'a>,
    ctx: &mut ParseContext<'_, S>,
    prefix_first: &str,
    prefix_next: &str,
) {
    let line_type = if prefix_first.is_empty() {
        LineType::Paragraph
    } else {
        // Infer depth from prefix indentation
        let indent_chars = prefix_first.len() - prefix_first.trim_start().len();
        let depth = (indent_chars / 2) + 1;
        LineType::ListItem(depth)
    };

    // Collect links up-front so hyperlinks remain clickable even when
    // the paragraph is split at inline-math boundaries.
    let link_start = ctx.link_refs.len();
    collect_inline_elements(node, 0, &mut ctx.images, &mut ctx.link_refs);
    let base_line = ctx.lines.len();

    let mut pending_spans: Vec<InlineSpan> = Vec::new();
    let mut is_first_chunk = true;

    for child in node.children() {
        let data = child.data.borrow();
        let math_literal = match &data.value {
            NodeValue::Math(m) if m.display_math == crate::reader_mode() => Some(m.literal.clone()),
            _ => None,
        };
        drop(data);

        if let Some(literal) = math_literal {
            // Flush accumulated text spans as paragraph/list-item lines
            flush_inline_spans(
                &pending_spans,
                ctx,
                line_type,
                is_first_chunk,
                prefix_first,
                prefix_next,
            );
            pending_spans.clear();
            is_first_chunk = false;

            if crate::reader_mode() {
                if ctx.lines.len() > base_line {
                    ctx.lines
                        .push(RenderedLine::new(String::new(), LineType::Empty));
                }
                emit_display_math(&literal, ctx);
                if child.next_sibling().is_some() {
                    ctx.lines
                        .push(RenderedLine::new(String::new(), LineType::Empty));
                }
                continue;
            }
            // Emit this inline math as an image placeholder
            if ctx.failed_math_srcs.contains(&literal) {
                // Fallback: render as inline Unicode text
                let text = crate::math::latex_to_unicode(&literal);
                let math_style = InlineStyle {
                    math: true,
                    ..InlineStyle::default()
                };
                pending_spans.push(InlineSpan::new(text, math_style));
            } else {
                emit_math_image_placeholder(&literal, ctx);
            }
        } else {
            // Accumulate non-math spans
            collect_inline_spans_recursive(child, InlineStyle::default(), &mut pending_spans);
        }
    }

    // Flush remaining text spans
    flush_inline_spans(
        &pending_spans,
        ctx,
        line_type,
        is_first_chunk,
        prefix_first,
        prefix_next,
    );

    // Fix up link line numbers to match rendered output lines.
    let prefix_len = prefix_next.len();
    let extra = fixup_link_lines(
        &mut ctx.link_refs[link_start..],
        &ctx.lines[base_line..],
        base_line,
        prefix_len,
    );
    ctx.link_refs.extend(extra);
}

/// Flush accumulated inline spans as wrapped paragraph or list-item lines.
fn flush_inline_spans<S: BuildHasher>(
    spans: &[InlineSpan],
    ctx: &mut ParseContext<'_, S>,
    line_type: LineType,
    is_first: bool,
    prefix_first: &str,
    prefix_next: &str,
) {
    if spans.is_empty() {
        return;
    }
    // Drop leading/trailing whitespace-only spans
    let start = spans
        .iter()
        .position(|s| !s.text().trim().is_empty())
        .unwrap_or(spans.len());
    let end = spans
        .iter()
        .rposition(|s| !s.text().trim().is_empty())
        .map_or(0, |i| i + 1);
    if start >= end {
        return;
    }
    let trimmed = &spans[start..end];
    if trimmed.is_empty() {
        return;
    }
    let prefix = if is_first { prefix_first } else { prefix_next };
    let wrapped = wrap_spans(trimmed, ctx.wrap_width, prefix, prefix_next);
    for line_spans in wrapped {
        let content = spans_to_string(&line_spans);
        ctx.lines
            .push(RenderedLine::with_spans(content, line_type, line_spans));
    }
}

fn ensure_trailing_empty_lines(lines: &mut Vec<RenderedLine>, count: usize) {
    let existing = lines
        .iter()
        .rev()
        .take_while(|line| matches!(line.line_type(), LineType::Empty))
        .count();
    for _ in existing..count {
        lines.push(RenderedLine::new(String::new(), LineType::Empty));
    }
}

fn render_blockquote<'a>(
    node: &'a AstNode<'a>,
    lines: &mut Vec<RenderedLine>,
    link_refs: &mut Vec<LinkRef>,
    images: &mut Vec<ImageRef>,
    wrap_width: usize,
    quote_depth: usize,
) {
    let prefix = quote_prefix(quote_depth);

    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Paragraph => {
                let spans = collect_inline_spans(child);
                let link_start = link_refs.len();
                collect_inline_elements(child, 0, images, link_refs);
                let base_line = lines.len();
                let wrapped = wrap_spans(&spans, wrap_width, &prefix, &prefix);
                for line_spans in wrapped {
                    let content = spans_to_string(&line_spans);
                    lines.push(RenderedLine::with_spans(
                        content,
                        LineType::BlockQuote,
                        line_spans,
                    ));
                }
                let extra = fixup_link_lines(
                    &mut link_refs[link_start..],
                    &lines[base_line..],
                    base_line,
                    prefix.len(),
                );
                link_refs.extend(extra);
            }
            NodeValue::BlockQuote => {
                render_blockquote(child, lines, link_refs, images, wrap_width, quote_depth + 1);
            }
            _ => {
                let link_start = link_refs.len();
                collect_inline_elements(child, 0, images, link_refs);
                let text = extract_text(child);
                let base_line = lines.len();
                for raw_line in text.lines() {
                    let spans = vec![InlineSpan::new(
                        raw_line.to_string(),
                        InlineStyle::default(),
                    )];
                    let wrapped = wrap_spans(&spans, wrap_width, &prefix, &prefix);
                    for line_spans in wrapped {
                        let content = spans_to_string(&line_spans);
                        lines.push(RenderedLine::with_spans(
                            content,
                            LineType::BlockQuote,
                            line_spans,
                        ));
                    }
                }
                let extra = fixup_link_lines(
                    &mut link_refs[link_start..],
                    &lines[base_line..],
                    base_line,
                    prefix.len(),
                );
                link_refs.extend(extra);
            }
        }
    }
}

fn quote_prefix(depth: usize) -> String {
    let mut prefix = String::from("  ");
    for _ in 0..depth {
        prefix.push('│');
        prefix.push(' ');
    }
    prefix
}

#[derive(Debug, Clone)]
struct TableCellRender {
    text: String,
    spans: Vec<InlineSpan>,
    links: std::ops::Range<usize>,
}

fn render_table<'a>(
    table_node: &'a AstNode<'a>,
    width: usize,
    link_refs: &mut Vec<LinkRef>,
    images: &mut Vec<ImageRef>,
) -> Vec<RenderedLine> {
    let CollectedTableRows {
        alignments,
        mut rows,
        has_header,
    } = collect_table_rows(table_node, link_refs, images);
    if rows.is_empty() {
        return Vec::new();
    }

    let num_cols = rows.iter().map(std::vec::Vec::len).max().unwrap_or(0);
    if num_cols == 0 {
        return Vec::new();
    }

    for row in &mut rows {
        while row.len() < num_cols {
            row.push(TableCellRender {
                text: String::new(),
                spans: Vec::new(),
                links: 0..0,
            });
        }
    }

    let mut col_widths = vec![1_usize; num_cols];
    for row in &rows {
        for (idx, cell) in row.iter().enumerate() {
            col_widths[idx] = col_widths[idx].max(display_width(&cell.text));
        }
    }

    if table_width(&col_widths) > width {
        return render_stacked_table(&rows, width, link_refs, has_header && crate::reader_mode());
    }
    let mid = render_table_inner_divider(&col_widths);

    let mut lines = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let output_line = lines.len();
        lines.push(render_table_row(row, &col_widths, &alignments));
        // Assign the correct output line to links collected from this row
        for cell in row {
            for link in &mut link_refs[cell.links.clone()] {
                link.line = output_line;
            }
        }
        if has_header && idx == 0 {
            lines.push(RenderedLine::new(mid.clone(), LineType::Table));
        }
    }
    lines
}

struct CollectedTableRows {
    alignments: Vec<TableAlignment>,
    rows: Vec<Vec<TableCellRender>>,
    has_header: bool,
}

fn collect_table_rows<'a>(
    table_node: &'a AstNode<'a>,
    link_refs: &mut Vec<LinkRef>,
    images: &mut Vec<ImageRef>,
) -> CollectedTableRows {
    let alignments = match &table_node.data.borrow().value {
        NodeValue::Table(table) => table.alignments.clone(),
        _ => Vec::new(),
    };

    let mut rows = Vec::new();
    let mut has_header = false;
    for row_node in table_node.children() {
        let is_header_row = matches!(row_node.data.borrow().value, NodeValue::TableRow(true));
        if is_header_row {
            has_header = true;
        }
        if !matches!(row_node.data.borrow().value, NodeValue::TableRow(_)) {
            continue;
        }

        let mut row_cells = Vec::new();
        for cell_node in row_node.children() {
            if !matches!(cell_node.data.borrow().value, NodeValue::TableCell) {
                continue;
            }
            let spans = normalize_inline_whitespace(&collect_inline_spans(cell_node));
            let text = spans_to_string(&spans);
            // Collect links from this cell; line will be fixed up later
            let link_start = link_refs.len();
            collect_inline_elements(cell_node, 0, images, link_refs);
            row_cells.push(TableCellRender {
                text,
                spans,
                links: link_start..link_refs.len(),
            });
        }
        rows.push(row_cells);
    }

    CollectedTableRows {
        alignments,
        rows,
        has_header,
    }
}

fn table_width(widths: &[usize]) -> usize {
    // Two padding cells per column and one separator between columns.
    widths.iter().sum::<usize>() + 3 * widths.len() - 1
}

/// Keep each logical row together when the grid would clip its rightmost cells.
fn render_stacked_table(
    rows: &[Vec<TableCellRender>],
    width: usize,
    links: &mut Vec<LinkRef>,
    repeat_headers: bool,
) -> Vec<RenderedLine> {
    let mut output = Vec::new();
    let (headers, records) = if repeat_headers && rows.len() > 1 {
        (rows[0].as_slice(), &rows[1..])
    } else {
        (&[][..], rows)
    };
    // Link fixup can split a label. Keep the original for subsequent records.
    let header_links: Vec<_> = headers
        .iter()
        .map(|cell| links[cell.links.clone()].to_vec())
        .collect();
    for (index, row) in records.iter().enumerate() {
        if index > 0 {
            output.push(RenderedLine::new("─".repeat(width), LineType::Table));
        }
        for (column, cell) in row.iter().enumerate() {
            let mut spans = Vec::new();
            if let Some(header) = headers.get(column) {
                let range = if index == 0 {
                    header.links.clone()
                } else {
                    let start = links.len();
                    links.extend_from_slice(&header_links[column]);
                    start..links.len()
                };
                let style = InlineStyle {
                    strong: true,
                    ..InlineStyle::default()
                };
                if header.text.is_empty() {
                    spans.push(InlineSpan::new(format!("#{}", column + 1), style));
                } else {
                    spans.extend(header.spans.iter().map(|span| {
                        let mut style = span.style();
                        style.strong = true;
                        InlineSpan::new(span.text().to_owned(), style)
                    }));
                }
                let label_width: usize = spans.iter().map(|span| display_width(span.text())).sum();
                if label_width + 2 + display_width(&cell.text) <= width {
                    spans.push(InlineSpan::new(": ".into(), style));
                    for link in &mut links[range] {
                        link.line = output.len();
                    }
                } else {
                    // Give the value the full width before breaking a long number.
                    push_stacked_cell(&mut output, &spans, width, links, range);
                    spans.clear();
                }
            }
            let value = if spans.is_empty() {
                &cell.spans
            } else {
                spans.extend_from_slice(&cell.spans);
                &spans
            };
            push_stacked_cell(&mut output, value, width, links, cell.links.clone());
        }
    }
    output
}

fn push_stacked_cell(
    output: &mut Vec<RenderedLine>,
    spans: &[InlineSpan],
    width: usize,
    links: &mut Vec<LinkRef>,
    range: std::ops::Range<usize>,
) {
    let start = output.len();
    for line in wrap_spans(spans, width, "", "") {
        output.push(RenderedLine::with_spans(
            spans_to_string(&line),
            LineType::Table,
            line,
        ));
    }
    if !range.is_empty() {
        let extra = fixup_link_lines(&mut links[range], &output[start..], start, 0);
        links.extend(extra);
    }
}

#[cfg(test)]
mod stacked_table_tests {
    use super::*;

    fn cell(text: &str) -> TableCellRender {
        TableCellRender {
            text: text.into(),
            spans: vec![InlineSpan::new(text.into(), InlineStyle::default())],
            links: 0..0,
        }
    }

    #[test]
    fn repeat_labels_and_use_full_width_for_decimal_values() {
        let rows = vec![
            vec![cell("名称"), cell("Rate")],
            vec![cell("👩‍💻"), cell("-0.00001230")],
            vec![cell("乙"), cell("12.5000")],
        ];
        let lines = render_stacked_table(&rows, 12, &mut Vec::new(), true);
        assert!(lines.iter().all(|line| display_width(line.content()) <= 12));
        assert_eq!(
            lines.iter().map(RenderedLine::content).collect::<Vec<_>>(),
            [
                "名称: 👩‍💻",
                "Rate",
                "-0.00001230",
                "────────────",
                "名称: 乙",
                "Rate",
                "12.5000"
            ]
        );
    }

    #[test]
    fn repeated_wrapped_header_links_follow_each_record() {
        let mut header = cell("abcdef");
        header.links = 0..1;
        let mut links = vec![LinkRef {
            text: header.text.clone(),
            url: "https://example.org".into(),
            line: 0,
        }];
        let rows = vec![vec![header], vec![cell("1")], vec![cell("2")]];
        let lines = render_stacked_table(&rows, 3, &mut links, true);
        assert_eq!(
            links.iter().map(|link| link.line).collect::<Vec<_>>(),
            [0, 1, 4, 5]
        );
        for link in links {
            assert_eq!(lines[link.line].content(), link.text);
        }
    }
}

fn render_table_inner_divider(widths: &[usize]) -> String {
    let mut out = String::new();
    for (idx, width) in widths.iter().enumerate() {
        out.push_str(&"─".repeat(width + 2));
        if idx + 1 < widths.len() {
            out.push('┼');
        }
    }
    out
}

fn render_table_row(
    cells: &[TableCellRender],
    widths: &[usize],
    alignments: &[TableAlignment],
) -> RenderedLine {
    let mut spans = Vec::new();
    for idx in 0..widths.len() {
        // Both Markdown and CSV rows are padded to the full column count.
        let mut content_spans = cells[idx].spans.clone();
        let content_width = display_width(&cells[idx].text);
        let padding = widths[idx].saturating_sub(content_width);

        spans.push(InlineSpan::new(" ".to_string(), InlineStyle::default()));
        match alignments.get(idx).copied().unwrap_or(TableAlignment::None) {
            TableAlignment::Right => {
                spans.push(InlineSpan::new(" ".repeat(padding), InlineStyle::default()));
                spans.append(&mut content_spans);
            }
            TableAlignment::Center => {
                let left = padding / 2;
                let right = padding - left;
                spans.push(InlineSpan::new(" ".repeat(left), InlineStyle::default()));
                spans.append(&mut content_spans);
                spans.push(InlineSpan::new(" ".repeat(right), InlineStyle::default()));
            }
            TableAlignment::Left | TableAlignment::None => {
                spans.append(&mut content_spans);
                spans.push(InlineSpan::new(" ".repeat(padding), InlineStyle::default()));
            }
        }
        if idx + 1 < widths.len() {
            spans.push(InlineSpan::new(" │".to_string(), InlineStyle::default()));
        }
    }
    let content = spans_to_string(&spans);
    RenderedLine::with_spans(content, LineType::Table, spans)
}

/// Render CSV content as table lines, reusing the existing table rendering infrastructure.
/// All rows are rendered; the TUI viewport handles paging/scrolling.
fn render_csv_as_table(csv_content: &str, width: usize) -> Vec<RenderedLine> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(csv_content.as_bytes());

    let mut rows: Vec<Vec<TableCellRender>> = Vec::new();
    for result in reader.records() {
        let Ok(record) = result else { continue };
        let cells: Vec<TableCellRender> = record
            .iter()
            .map(|field| {
                let text = if crate::reader_mode() {
                    field.trim().replace(['\r', '\n', '\t'], " ")
                } else {
                    field.trim().to_string()
                };
                let spans = vec![InlineSpan::new(text.clone(), InlineStyle::default())];
                TableCellRender {
                    text,
                    spans,
                    links: 0..0,
                }
            })
            .collect();
        if !cells.is_empty() {
            rows.push(cells);
        }
    }

    if rows.is_empty() {
        return Vec::new();
    }

    let num_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if num_cols == 0 {
        return Vec::new();
    }

    // Pad rows to have equal column counts
    for row in &mut rows {
        while row.len() < num_cols {
            row.push(TableCellRender {
                text: String::new(),
                spans: Vec::new(),
                links: 0..0,
            });
        }
    }

    // Calculate column widths
    let mut col_widths = vec![1_usize; num_cols];
    for row in &rows {
        for (idx, cell) in row.iter().enumerate() {
            col_widths[idx] = col_widths[idx].max(display_width(&cell.text));
        }
    }

    if table_width(&col_widths) > width {
        return render_stacked_table(&rows, width, &mut Vec::new(), crate::reader_mode());
    }

    // All columns left-aligned (CSV has no alignment info)
    let alignments = vec![comrak::nodes::TableAlignment::None; num_cols];
    let mid = render_table_inner_divider(&col_widths);

    let mut lines = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        lines.push(render_table_row(row, &col_widths, &alignments));
        // First row is treated as header
        if idx == 0 {
            lines.push(RenderedLine::new(mid.clone(), LineType::Table));
        }
    }

    lines
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

fn normalize_inline_whitespace(spans: &[InlineSpan]) -> Vec<InlineSpan> {
    let mut result = Vec::new();
    let mut pending_space = None;
    for token in spans.iter().flat_map(split_inline_tokens) {
        if token.text().chars().all(char::is_whitespace) {
            if !result.is_empty() {
                pending_space = Some(token.style());
            }
            continue;
        }
        if let Some(style) = pending_space.take() {
            result.push(InlineSpan::new(" ".to_string(), style));
        }
        result.push(token);
    }
    result
}

fn render_superscript_text(text: &str) -> String {
    render_script_text(text, true)
}

fn render_subscript_text(text: &str) -> String {
    render_script_text(text, false)
}

fn render_script_text(text: &str, superscript: bool) -> String {
    let Some(mapped) = map_script_chars(text, superscript) else {
        return if superscript {
            format!("^({text})")
        } else {
            format!("_({text})")
        };
    };
    mapped
}

fn render_footnote_reference(name: &str) -> String {
    // Reuse the same superscript renderer as inline superscript, but only for
    // numeric footnote labels to avoid uneven glyph spacing in some fonts.
    if name.chars().all(|c| c.is_ascii_digit()) {
        return render_superscript_text(name);
    }
    format!("[^{name}]")
}

fn map_script_chars(text: &str, superscript: bool) -> Option<String> {
    let mut mapped = String::new();
    for ch in text.chars() {
        let mapped_char = if superscript {
            superscript_char(ch)
        } else {
            subscript_char(ch)
        }?;
        mapped.push(mapped_char);
    }
    Some(mapped)
}

const fn superscript_char(ch: char) -> Option<char> {
    match ch {
        'a' => Some('ᵃ'),
        'b' => Some('ᵇ'),
        'c' => Some('ᶜ'),
        'd' => Some('ᵈ'),
        'e' => Some('ᵉ'),
        'f' => Some('ᶠ'),
        'g' => Some('ᵍ'),
        'h' => Some('ʰ'),
        '0' => Some('⁰'),
        '1' => Some('¹'),
        '2' => Some('²'),
        '3' => Some('³'),
        '4' => Some('⁴'),
        '5' => Some('⁵'),
        '6' => Some('⁶'),
        '7' => Some('⁷'),
        '8' => Some('⁸'),
        '9' => Some('⁹'),
        'j' => Some('ʲ'),
        'k' => Some('ᵏ'),
        'l' => Some('ˡ'),
        'm' => Some('ᵐ'),
        'o' => Some('ᵒ'),
        'p' => Some('ᵖ'),
        'r' => Some('ʳ'),
        's' => Some('ˢ'),
        't' => Some('ᵗ'),
        'u' => Some('ᵘ'),
        'v' => Some('ᵛ'),
        'w' => Some('ʷ'),
        'x' => Some('ˣ'),
        'y' => Some('ʸ'),
        'z' => Some('ᶻ'),
        '+' => Some('⁺'),
        '-' => Some('⁻'),
        '=' => Some('⁼'),
        '(' => Some('⁽'),
        ')' => Some('⁾'),
        'n' => Some('ⁿ'),
        'i' => Some('ⁱ'),
        _ => None,
    }
}

const fn subscript_char(ch: char) -> Option<char> {
    match ch {
        '0' => Some('₀'),
        '1' => Some('₁'),
        '2' => Some('₂'),
        '3' => Some('₃'),
        '4' => Some('₄'),
        '5' => Some('₅'),
        '6' => Some('₆'),
        '7' => Some('₇'),
        '8' => Some('₈'),
        '9' => Some('₉'),
        '+' => Some('₊'),
        '-' => Some('₋'),
        '=' => Some('₌'),
        '(' => Some('₍'),
        ')' => Some('₎'),
        'a' => Some('ₐ'),
        'e' => Some('ₑ'),
        'h' => Some('ₕ'),
        'i' => Some('ᵢ'),
        'j' => Some('ⱼ'),
        'k' => Some('ₖ'),
        'l' => Some('ₗ'),
        'm' => Some('ₘ'),
        'n' => Some('ₙ'),
        'o' => Some('ₒ'),
        'p' => Some('ₚ'),
        'r' => Some('ᵣ'),
        's' => Some('ₛ'),
        't' => Some('ₜ'),
        'u' => Some('ᵤ'),
        'v' => Some('ᵥ'),
        'x' => Some('ₓ'),
        _ => None,
    }
}

fn extract_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut text = String::new();
    extract_text_recursive(node, &mut text);
    text
}

fn collect_inline_spans<'a>(node: &'a AstNode<'a>) -> Vec<InlineSpan> {
    let mut spans = Vec::new();
    collect_inline_spans_recursive(node, InlineStyle::default(), &mut spans);
    spans
}

fn collect_inline_spans_recursive<'a>(
    node: &'a AstNode<'a>,
    style: InlineStyle,
    spans: &mut Vec<InlineSpan>,
) {
    match &node.data.borrow().value {
        NodeValue::List(_) | NodeValue::Item(_) => {}

        NodeValue::Text(t) => {
            push_text_with_footnote_fallback(spans, t, style);
        }
        NodeValue::Code(code) => {
            let mut code_style = style;
            code_style.code = true;
            code_style.emphasis = false;
            code_style.strong = false;
            code_style.strikethrough = false;
            spans.push(InlineSpan::new(code.literal.clone(), code_style));
        }
        NodeValue::Emph => {
            let mut next = style;
            next.emphasis = true;
            for child in node.children() {
                collect_inline_spans_recursive(child, next, spans);
            }
        }
        NodeValue::Strong => {
            let mut next = style;
            next.strong = true;
            for child in node.children() {
                collect_inline_spans_recursive(child, next, spans);
            }
        }
        NodeValue::Strikethrough => {
            let mut next = style;
            next.strikethrough = true;
            for child in node.children() {
                collect_inline_spans_recursive(child, next, spans);
            }
        }
        NodeValue::Superscript => {
            let mut inner = String::new();
            for child in node.children() {
                inner.push_str(&extract_text(child));
            }
            spans.push(InlineSpan::new(render_superscript_text(&inner), style));
        }
        NodeValue::Subscript => {
            let mut inner = String::new();
            for child in node.children() {
                inner.push_str(&extract_text(child));
            }
            spans.push(InlineSpan::new(render_subscript_text(&inner), style));
        }
        NodeValue::Link(_) => {
            let mut next = style;
            next.link = true;
            for child in node.children() {
                collect_inline_spans_recursive(child, next, spans);
            }
        }
        NodeValue::FootnoteReference(reference) => {
            spans.push(InlineSpan::new(
                render_footnote_reference(&reference.name),
                style,
            ));
        }
        NodeValue::Math(math) => {
            let mut math_style = style;
            math_style.math = true;
            let text = crate::math::latex_to_unicode(&math.literal);
            spans.push(InlineSpan::new(text, math_style));
        }
        NodeValue::SoftBreak | NodeValue::LineBreak => {
            spans.push(InlineSpan::new(" ".to_string(), style));
        }
        _ => {
            for child in node.children() {
                collect_inline_spans_recursive(child, style, spans);
            }
        }
    }
}

fn find_task_marker<'a>(node: &'a AstNode<'a>) -> Option<&'static str> {
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::TaskItem(symbol) => {
                return Some(if symbol.is_some() { "✓" } else { "□" });
            }
            _ => {
                if let Some(found) = find_task_marker(child) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn extract_text_recursive<'a>(node: &'a AstNode<'a>, text: &mut String) {
    match &node.data.borrow().value {
        NodeValue::Text(t) => {
            text.push_str(&render_text_with_footnote_fallback(t));
        }
        NodeValue::Code(c) => {
            text.push('`');
            text.push_str(&c.literal);
            text.push('`');
        }
        NodeValue::Superscript => {
            let mut inner = String::new();
            for child in node.children() {
                extract_text_recursive(child, &mut inner);
            }
            text.push_str(&render_superscript_text(&inner));
        }
        NodeValue::Subscript => {
            let mut inner = String::new();
            for child in node.children() {
                extract_text_recursive(child, &mut inner);
            }
            text.push_str(&render_subscript_text(&inner));
        }
        NodeValue::FootnoteReference(reference) => {
            text.push_str(&render_footnote_reference(&reference.name));
        }
        NodeValue::Math(math) => {
            text.push_str(&crate::math::latex_to_unicode(&math.literal));
        }
        NodeValue::SoftBreak | NodeValue::LineBreak => {
            text.push('\n');
        }
        _ => {
            for child in node.children() {
                extract_text_recursive(child, text);
            }
        }
    }
}

fn wrap_spans(
    spans: &[InlineSpan],
    width: usize,
    prefix_first: &str,
    prefix_next: &str,
) -> Vec<Vec<InlineSpan>> {
    if crate::reader_mode() {
        return wrap_reader_spans(spans, width, prefix_first, prefix_next);
    }
    let tokens = spans.iter().flat_map(split_inline_tokens);

    let mut lines: Vec<Vec<InlineSpan>> = Vec::new();
    let mut current: Vec<InlineSpan> = Vec::new();
    let mut current_len = 0usize;
    let mut has_word = false;

    let start_new_line = |prefix: &str,
                          current: &mut Vec<InlineSpan>,
                          current_len: &mut usize,
                          has_word: &mut bool| {
        current.clear();
        if prefix.is_empty() {
            *current_len = 0;
        } else {
            current.push(InlineSpan::new(prefix.to_string(), InlineStyle::default()));
            *current_len = UnicodeWidthStr::width(prefix);
        }
        *has_word = false;
    };

    start_new_line(prefix_first, &mut current, &mut current_len, &mut has_word);

    for token in tokens {
        let token_len = UnicodeWidthStr::width(token.text());
        let token_is_ws = token.text().chars().all(char::is_whitespace);

        if current_len + token_len > width && has_word {
            lines.push(current.clone());
            start_new_line(prefix_next, &mut current, &mut current_len, &mut has_word);
        }

        if token_is_ws && !has_word {
            // Drop leading whitespace at wrapped line starts.
            continue;
        }

        if !token_is_ws && current_len + token_len > width {
            // A space-free run can exceed a whole line. Keep each grapheme
            // intact, even when the viewport cannot fit a single wide glyph.
            let mut start = 0;
            for (offset, cluster) in token.text().grapheme_indices(true) {
                let columns = display_width(cluster);
                if current_len + columns > width && offset > start {
                    current.push(InlineSpan::new(
                        token.text()[start..offset].to_string(),
                        token.style(),
                    ));
                    lines.push(std::mem::take(&mut current));
                    start_new_line(prefix_next, &mut current, &mut current_len, &mut has_word);
                    start = offset;
                }
                current_len += columns;
            }
            current.push(InlineSpan::new(
                token.text()[start..].to_string(),
                token.style(),
            ));
        } else {
            current_len += token_len;
            current.push(token);
        }
        has_word = true;
    }

    if current.is_empty() && !prefix_first.is_empty() {
        current.push(InlineSpan::new(
            prefix_first.to_string(),
            InlineStyle::default(),
        ));
    }

    lines.push(current);
    lines
}

// Find breaks in the complete paragraph. A Markdown style boundary can occur
// inside a word, a punctuation pair, or even an extended grapheme.
fn wrap_reader_spans(
    spans: &[InlineSpan],
    width: usize,
    prefix_first: &str,
    prefix_next: &str,
) -> Vec<Vec<InlineSpan>> {
    let text = spans_to_string(spans);
    let mut ends = Vec::with_capacity(spans.len());
    let mut end = 0;
    for span in spans {
        end += span.text().len();
        ends.push(end);
    }

    let segmenter = icu_segmenter::LineSegmenter::new_dictionary();
    let mut breaks = segmenter.segment_str(&text).peekable();
    let mut lines = Vec::new();
    let skip_spaces = |from: usize| {
        text[from..]
            .grapheme_indices(true)
            .find(|(_, g)| !g.chars().all(char::is_whitespace))
            .map_or(text.len(), |(offset, _)| from + offset)
    };
    let mut start = skip_spaces(0);
    loop {
        let prefix = if lines.is_empty() {
            prefix_first
        } else {
            prefix_next
        };
        let available = width.saturating_sub(display_width(prefix));
        let mut line = Vec::new();
        if !prefix.is_empty() {
            line.push(InlineSpan::new(prefix.to_owned(), InlineStyle::default()));
        }

        let mut columns = 0;
        let mut preferred = None;
        let mut fallback = None;
        let mut stop = text.len();
        for (offset, cluster) in text[start..].grapheme_indices(true) {
            let at = start + offset;
            if offset > 0 {
                while breaks.next_if(|&pos| pos < at).is_some() {}
                let before = &text[..at];
                let after = &text[at..];
                let safe = !before.ends_with(['（', '《', '〈', '【', '「', '『', '“', '‘', '('])
                    && !after.starts_with([
                        '，', '。', '、', '！', '？', '：', '；', '）', '》', '〉', '】', '」',
                        '』', '”', '’', ',', '.', '!', '?', ':', ';', ')',
                    ]);
                if safe {
                    fallback = Some(at);
                    if breaks.peek() == Some(&at) {
                        let idx = ends.partition_point(|&end| end < at);
                        let style = spans[idx].style();
                        let internal = at < ends[idx];
                        let atomic = internal
                            && (style.math
                                || ((style.code || style.link) && !before.ends_with(' ')));
                        let unit = before.ends_with(' ')
                            && before.trim_end().ends_with(|c: char| c.is_ascii_digit())
                            && after.starts_with(|c: char| c.is_ascii_alphabetic() || c == 'μ');
                        if !atomic && !unit {
                            preferred = Some(at);
                        }
                    }
                }
            }
            columns += display_width(cluster);
            if offset > 0 && columns > available {
                stop = if cluster.chars().all(char::is_whitespace) {
                    at
                } else {
                    preferred.or(fallback).unwrap_or(at)
                };
                break;
            }
        }

        let visible_end = if stop == text.len() {
            stop
        } else {
            text[start..stop]
                .grapheme_indices(true)
                .rfind(|(_, g)| !g.chars().all(char::is_whitespace))
                .map_or(start, |(offset, g)| start + offset + g.len())
        };
        let mut idx = ends.partition_point(|&end| end <= start);
        while start < visible_end {
            let until = ends[idx].min(visible_end);
            if start < until {
                line.push(InlineSpan::new(
                    text[start..until].to_owned(),
                    spans[idx].style(),
                ));
            }
            start = until;
            idx += 1;
        }
        lines.push(line);
        start = skip_spaces(stop);
        if start == text.len() {
            return lines;
        }
    }
}

#[cfg(test)]
mod reader_wrap_tests {
    use super::*;

    fn plain(text: &str) -> InlineSpan {
        InlineSpan::new(text.to_owned(), InlineStyle::default())
    }

    #[test]
    fn punctuation_stays_with_its_neighbor_across_styles() {
        let strong = InlineStyle {
            strong: true,
            ..InlineStyle::default()
        };
        let spans = [
            plain("甲乙"),
            InlineSpan::new("，".into(), strong),
            plain("丙"),
        ];
        let lines = wrap_reader_spans(&spans, 4, "", "");
        assert_eq!(
            lines.iter().map(|l| spans_to_string(l)).collect::<Vec<_>>(),
            ["甲", "乙，", "丙"]
        );
        assert_eq!(lines[1][1].style(), strong);

        let spans = [
            plain("甲《"),
            InlineSpan::new("乙".into(), strong),
            plain("丙"),
        ];
        let lines = wrap_reader_spans(&spans, 4, "", "");
        assert_eq!(spans_to_string(&lines[1]), "《乙");
    }

    #[test]
    fn mixed_words_and_graphemes_survive_style_changes() {
        let emphasis = InlineStyle {
            emphasis: true,
            ..InlineStyle::default()
        };
        let spans = [plain("甲Ru"), InlineSpan::new("st乙".into(), emphasis)];
        let lines = wrap_reader_spans(&spans, 6, "> ", "  ");
        assert_eq!(spans_to_string(&lines[1]), "  Rust");
        assert_eq!(lines[1][2].style(), emphasis);

        let spans = [
            plain("👩"),
            InlineSpan::new("\u{200d}💻e\u{301}".into(), emphasis),
        ];
        let lines = wrap_reader_spans(&spans, 1, "", "");
        assert_eq!(spans_to_string(&lines[0]), "👩‍💻");
        assert_eq!(spans_to_string(&lines[1]), "e\u{301}");
    }
}

fn push_text_with_footnote_fallback(spans: &mut Vec<InlineSpan>, text: &str, style: InlineStyle) {
    let rendered = render_text_with_footnote_fallback(text);
    if !rendered.is_empty() {
        spans.push(InlineSpan::new(rendered, style));
    }
}

fn render_text_with_footnote_fallback(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' && i + 3 < chars.len() && chars[i + 1] == '^' {
            let mut j = i + 2;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 2 && j < chars.len() && chars[j] == ']' {
                let digits: String = chars[i + 2..j].iter().collect();
                out.push_str(&render_superscript_text(&digits));
                i = j + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn split_inline_tokens(span: &InlineSpan) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut ws_state: Option<bool> = None;

    for ch in span.text().chars() {
        let is_ws = ch.is_whitespace();
        match ws_state {
            Some(state) if state == is_ws => {
                buf.push(ch);
            }
            Some(_) => {
                out.push(InlineSpan::new(std::mem::take(&mut buf), span.style()));
                buf.push(ch);
                ws_state = Some(is_ws);
            }
            None => {
                buf.push(ch);
                ws_state = Some(is_ws);
            }
        }
    }

    if !buf.is_empty() {
        out.push(InlineSpan::new(buf, span.style()));
    }

    out
}

fn spans_to_string(spans: &[InlineSpan]) -> String {
    let mut content = String::new();
    for span in spans {
        content.push_str(span.text());
    }
    content
}

fn truncate_spans(spans: &[InlineSpan], max_len: usize) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    let mut remaining = max_len;
    for span in spans {
        if remaining == 0 {
            break;
        }
        let mut taken = String::new();
        let mut used = 0usize;
        for ch in span.text().chars() {
            let w = ch.width().unwrap_or(0);
            if used + w > remaining {
                break;
            }
            taken.push(ch);
            used += w;
        }
        if used > 0 {
            out.push(InlineSpan::new(taken, span.style()));
            remaining = remaining.saturating_sub(used);
        }
    }
    out
}

/// Keep prose on both sides of an inline figure. Resolve each run's links
/// before inserting image rows, since their labels can also occur in prose.
fn emit_mixed_figures<'a, S: BuildHasher>(node: &'a AstNode<'a>, ctx: &mut ParseContext<'_, S>) {
    let mut spans = Vec::new();
    let mut links = Vec::new();
    let flush =
        |ctx: &mut ParseContext<'_, S>, spans: &mut Vec<InlineSpan>, links: &mut Vec<LinkRef>| {
            let start = ctx.lines.len();
            flush_inline_spans(spans, ctx, LineType::Paragraph, true, "", "");
            let extra = fixup_link_lines(links, &ctx.lines[start..], start, 0);
            ctx.link_refs.append(links);
            ctx.link_refs.extend(extra);
            spans.clear();
        };
    for child in node.children() {
        let data = child.data.borrow();
        let (image, target) = match &data.value {
            NodeValue::Image(_) => (Some(child), None),
            NodeValue::Link(link) if child.children().count() == 1 => (
                child
                    .first_child()
                    .filter(|n| matches!(n.data.borrow().value, NodeValue::Image(_))),
                Some(&link.url),
            ),
            _ => (None, None),
        };
        if let Some(image) = image
            && let NodeValue::Image(img) = &image.data.borrow().value
        {
            flush(ctx, &mut spans, &mut links);
            if !ctx.lines.is_empty() {
                ensure_trailing_empty_lines(&mut ctx.lines, 1);
            }
            let link_count = ctx.link_refs.len();
            let start = ctx.lines.len();
            let alt = extract_text(image);
            emit_image(ctx, &img.url, &alt);
            if let Some(target) = target {
                ctx.link_refs.truncate(link_count);
                ctx.link_refs.push(LinkRef {
                    text: alt,
                    url: target.clone(),
                    line: start,
                });
            }
            if child.next_sibling().is_some() {
                ensure_trailing_empty_lines(&mut ctx.lines, 1);
            }
        } else {
            collect_inline_elements(child, ctx.lines.len(), &mut ctx.images, &mut links);
            collect_inline_spans_recursive(child, InlineStyle::default(), &mut spans);
        }
    }
    flush(ctx, &mut spans, &mut links);
}

/// Collect images from a paragraph node, returning (alt, src) pairs.
fn collect_paragraph_images<'a>(node: &'a AstNode<'a>) -> Vec<(String, String)> {
    let mut images = Vec::new();
    collect_paragraph_images_recursive(node, &mut images);
    images
}

fn collect_paragraph_images_recursive<'a>(
    node: &'a AstNode<'a>,
    images: &mut Vec<(String, String)>,
) {
    match &node.data.borrow().value {
        NodeValue::Image(image) => {
            let alt = extract_text(node);
            images.push((alt, image.url.clone()));
        }
        _ => {
            for child in node.children() {
                collect_paragraph_images_recursive(child, images);
            }
        }
    }
}

/// After wrapping, fix up `LinkRef.line` values so each link points to
/// the actual rendered line that contains its text, not the first line
/// of the paragraph.
///
/// When link text wraps across multiple rendered lines, the original
/// `LinkRef` is updated to cover the first line and additional `LinkRef`
/// entries (one per extra line) are returned so that every line containing
/// part of the link text is clickable.
///
/// `prefix_len` is the byte length of the continuation prefix (e.g.
/// blockquote marker or list indent) skipped when matching fragments.
fn fixup_link_lines(
    links: &mut [LinkRef],
    wrapped_lines: &[RenderedLine],
    base_line: usize,
    prefix_len: usize,
) -> Vec<LinkRef> {
    // Track which (line_index, byte_offset) occurrences have been claimed
    // so duplicate link text (e.g., two links both labelled "here") each
    // match a distinct occurrence in the rendered output.
    let mut claimed: Vec<(usize, usize)> = Vec::new();
    let mut extra: Vec<LinkRef> = Vec::new();

    for link in links.iter_mut() {
        if link.text.is_empty() {
            continue;
        }
        // First pass: try to find the full link text on a single line.
        let mut found = false;
        for (i, line) in wrapped_lines.iter().enumerate() {
            let content = line.content();
            let mut search = 0usize;
            while let Some(pos) = content[search..].find(&link.text) {
                let byte_offset = search + pos;
                if !claimed.contains(&(i, byte_offset)) {
                    link.line = base_line + i;
                    claimed.push((i, byte_offset));
                    found = true;
                    break;
                }
                search = byte_offset + link.text.len();
            }
            if found {
                break;
            }
        }

        if found || wrapped_lines.len() < 2 {
            continue;
        }

        // A wrap can consume whitespace or split a continuous run. Match
        // actual line fragments against the label without inventing spaces.
        if let Some(parts) = wrapped_link_parts(&link.text, wrapped_lines, prefix_len, &claimed) {
            for (index, (line, offset, text)) in parts.into_iter().enumerate() {
                claimed.push((line, offset));
                if index == 0 {
                    link.line = base_line + line;
                    text.clone_into(&mut link.text);
                } else {
                    extra.push(LinkRef {
                        text: text.to_string(),
                        url: link.url.clone(),
                        line: base_line + line,
                    });
                }
            }
        }
    }

    extra
}

fn wrapped_link_parts<'a>(
    label: &str,
    lines: &'a [RenderedLine],
    prefix_len: usize,
    claimed: &[(usize, usize)],
) -> Option<Vec<(usize, usize, &'a str)>> {
    let first = label.chars().next()?;
    for (i, line) in lines.iter().enumerate() {
        let content = line.content().trim_end();
        for (offset, _) in content.match_indices(first) {
            if claimed.contains(&(i, offset)) {
                continue;
            }
            let start = &content[offset..];
            let Some(mut rest) = label.strip_prefix(start) else {
                continue;
            };
            let mut parts = vec![(i, offset, start)];
            for (j, next) in lines.iter().enumerate().skip(i + 1) {
                rest = rest.trim_start();
                let fragment = next.content().get(prefix_len..)?.trim_end();
                if fragment.is_empty() || rest.is_empty() {
                    break;
                }
                if fragment.starts_with(rest) {
                    parts.push((j, prefix_len, &fragment[..rest.len()]));
                    return Some(parts);
                }
                let Some(tail) = rest.strip_prefix(fragment) else {
                    break;
                };
                parts.push((j, prefix_len, fragment));
                rest = tail;
            }
        }
    }
    None
}

fn collect_inline_elements<'a>(
    node: &'a AstNode<'a>,
    base_line: usize,
    images: &mut Vec<ImageRef>,
    links: &mut Vec<LinkRef>,
) {
    match &node.data.borrow().value {
        NodeValue::Image(image) => {
            let alt = extract_text(node);
            let src = image.url.clone();
            images.push(ImageRef {
                alt,
                src,
                line_range: base_line..base_line + 1,
            });
        }
        NodeValue::Link(link) => {
            // Use rendered inline text so code-style link labels (e.g. [`foo`])
            // match what appears on screen for clickable line fixups.
            let text = spans_to_string(&collect_inline_spans(node));
            let url = link.url.clone();
            links.push(LinkRef {
                text,
                url,
                line: base_line,
            });
        }
        NodeValue::FootnoteReference(reference) => {
            links.push(LinkRef {
                text: render_footnote_reference(&reference.name),
                url: format!("footnote:{}", reference.name),
                line: base_line,
            });
        }
        NodeValue::Text(t) => {
            // When comrak emits [^N] as plain text (no matching definition),
            // render_text_with_footnote_fallback converts it to superscript.
            // We need to create LinkRefs for these too.
            collect_text_footnote_links(t, base_line, links);
        }
        _ => {
            for child in node.children() {
                collect_inline_elements(child, base_line, images, links);
            }
        }
    }
}

/// Scan a plain text string for `[^N]` footnote patterns (the same ones that
/// `render_text_with_footnote_fallback` converts to superscript) and create
/// `LinkRef` entries so they are clickable.
fn collect_text_footnote_links(text: &str, base_line: usize, links: &mut Vec<LinkRef>) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '[' && i + 3 < chars.len() && chars[i + 1] == '^' {
            let mut j = i + 2;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 2 && j < chars.len() && chars[j] == ']' {
                let digits: String = chars[i + 2..j].iter().collect();
                links.push(LinkRef {
                    text: render_superscript_text(&digits),
                    url: format!("footnote:{digits}"),
                    line: base_line,
                });
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
}

/// Extract `(src, alt)` pairs from `<img>` tags in raw HTML.
fn extract_html_images(html: &str) -> Vec<(String, String)> {
    let mut results = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut search = 0;
    while let Some(pos) = lower[search..].find("<img") {
        let abs = search + pos;
        // Find the end of this tag
        let tag_end = match html[abs..].find('>') {
            Some(e) => abs + e + 1,
            None => break,
        };
        let tag = &html[abs..tag_end];
        if let Some(src) = extract_html_attr(tag, "src") {
            let alt = extract_html_attr(tag, "alt").unwrap_or_default();
            results.push((src, alt));
        }
        search = tag_end;
    }
    results
}

/// Extract the value of an HTML attribute from a tag string.
fn extract_html_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let pattern = format!("{attr_name}=");
    let pos = lower.find(&pattern)?;
    let after = &tag[pos + pattern.len()..];
    let trimmed = after.trim_start();
    if let Some(content) = trimmed.strip_prefix('"') {
        let end = content.find('"')?;
        Some(content[..end].to_string())
    } else if let Some(content) = trimmed.strip_prefix('\'') {
        let end = content.find('\'')?;
        Some(content[..end].to_string())
    } else {
        // Unquoted attribute value - take until whitespace or >
        let end = trimmed
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(trimmed.len());
        if end > 0 {
            Some(trimmed[..end].to_string())
        } else {
            None
        }
    }
}

/// Keep captions outside the image and link hit area. In reader mode they
/// follow the image, matching the placement of HTML figure captions.
fn emit_image<S: BuildHasher>(ctx: &mut ParseContext<'_, S>, src: &str, alt: &str) {
    let height = ctx.image_heights.get(src).copied().unwrap_or(1).max(1);
    let article = ctx.article && src.starts_with("article://");
    let below = article || crate::reader_mode();
    let caption = !alt.is_empty() && (article || ctx.image_heights.contains_key(src));
    if caption && !below {
        ctx.lines
            .push(RenderedLine::new(format!("    {alt}"), LineType::Image));
    }
    let start = ctx.lines.len();
    let label = if below && (caption || src.starts_with("data:")) {
        "[图片]".to_owned()
    } else {
        format!("[Image: {}]", if alt.is_empty() { src } else { alt })
    };
    ctx.lines
        .push(RenderedLine::new(label.clone(), LineType::Image));
    ctx.lines
        .extend((1..height).map(|_| RenderedLine::new(String::new(), LineType::Image)));
    ctx.images.push(ImageRef {
        alt: alt.to_owned(),
        src: src.to_owned(),
        line_range: start..ctx.lines.len(),
    });
    if !(article || below && src.starts_with("data:")) {
        ctx.link_refs.push(LinkRef {
            text: if caption && below {
                alt.to_owned()
            } else {
                label
            },
            url: src.to_owned(),
            line: start,
        });
    }
    if caption && below {
        let spans = [InlineSpan::new(alt.to_owned(), InlineStyle::default())];
        let width = ctx.wrap_width.saturating_sub(2).max(1);
        for line in wrap_spans(&spans, width, "", "") {
            ctx.lines.push(RenderedLine::with_spans(
                spans_to_string(&line),
                LineType::Caption,
                line,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_treats_article_markers_as_ordinary_content() {
        let doc = parse("\u{e000}text\n\n![alt](article://0)").unwrap();
        let first = doc.line_at(0).unwrap();
        assert_eq!(first.content(), "\u{e000}text");
        assert_eq!(*first.line_type(), LineType::Paragraph);
        assert_eq!(doc.images()[0].src, "article://0");
        assert!(
            doc.visible_lines(0, 10)
                .iter()
                .all(|line| *line.line_type() != LineType::Caption)
        );
    }

    #[test]
    fn test_parse_empty_document() {
        let doc = parse("").unwrap();
        assert_eq!(doc.line_count(), 0);
    }

    #[test]
    fn test_parse_simple_paragraph() {
        let doc = parse("Hello world").unwrap();
        assert!(doc.line_count() >= 1);
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| l.content().contains("Hello")));
    }

    #[test]
    fn test_parse_heading() {
        let doc = parse("# Title").unwrap();
        assert_eq!(doc.headings().len(), 1);
        assert_eq!(doc.headings()[0].text, "Title");
        assert_eq!(doc.headings()[0].level, 1);
    }

    #[test]
    fn test_parse_multiple_headings() {
        let doc = parse("# One\n\n## Two\n\n### Three").unwrap();
        assert_eq!(doc.headings().len(), 3);
        assert_eq!(doc.headings()[0].level, 1);
        assert_eq!(doc.headings()[1].level, 2);
        assert_eq!(doc.headings()[2].level, 3);
    }

    #[test]
    fn test_parse_code_block() {
        let doc = parse("```rust\nfn main() {}\n```").unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| *l.line_type() == LineType::CodeBlock));
    }

    #[test]
    fn test_parse_list() {
        let doc = parse("- Item 1\n- Item 2").unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| l.content().contains("Item 1")));
    }

    #[test]
    fn test_parse_link() {
        let doc = parse("[Click here](https://example.com)").unwrap();
        assert_eq!(doc.links().len(), 1);
        assert_eq!(doc.links()[0].url, "https://example.com");
    }

    #[test]
    fn test_parse_image() {
        let doc = parse("![Alt text](image.png)").unwrap();
        assert_eq!(doc.images().len(), 1);
        assert_eq!(doc.images()[0].alt, "Alt text");
        assert_eq!(doc.images()[0].src, "image.png");
    }

    #[test]
    fn test_parse_blockquote() {
        let doc = parse("> This is a quote").unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| *l.line_type() == LineType::BlockQuote));
        assert!(lines.iter().any(|l| l.content().starts_with("  │ ")));
        assert!(!lines.iter().any(|l| l.content().starts_with("> ")));
    }

    #[test]
    fn test_blockquote_wraps_with_quote_prefix() {
        let md = "> This is a long block quote line that should wrap and keep the quote prefix.";
        let doc = Document::parse_with_layout(md, 30).unwrap();
        let lines = doc.visible_lines(0, 20);
        let quote_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::BlockQuote)
            .collect();
        assert!(quote_lines.len() > 1);
        for line in quote_lines {
            assert!(line.content().starts_with("  │ "));
            assert!(unicode_width::UnicodeWidthStr::width(line.content()) <= 30);
        }
    }

    #[test]
    fn heading_wrap_preserves_level_anchor_and_link() {
        let doc = Document::parse_with_layout("### 中文标题[链接](#target)", 8).unwrap();
        assert_eq!(doc.headings().len(), 1);
        let heading = &doc.headings()[0];
        assert_eq!(heading.level, 3);
        assert_eq!(heading.text, "中文标题链接");
        let first = doc.line_at(heading.line).unwrap();
        assert_eq!(*first.line_type(), LineType::Heading(3));
        let link = &doc.links()[0];
        assert_eq!(link.url, "#target");
        if crate::reader_mode() {
            assert_eq!(first.content(), "中文标题");
            assert_eq!(link.line, heading.line + 1);
            let second = doc.line_at(link.line).unwrap();
            assert_eq!(*second.line_type(), LineType::Heading(3));
            assert_eq!(second.content(), "链接");
        } else {
            assert_eq!(first.content(), "### 中文标题链接");
            assert_eq!(link.line, heading.line);
        }
    }

    #[test]
    fn test_heading_line_numbers() {
        let doc = parse("# First\n\nParagraph\n\n# Second").unwrap();
        assert_eq!(doc.headings().len(), 2);
        // Headings have two rows above them.
        assert_eq!(doc.headings()[0].line, 2);
        // Second heading should be after the first heading + empty + paragraph + empty
        assert!(doc.headings()[1].line > doc.headings()[0].line);
    }

    #[test]
    fn test_heading_has_two_rows_above() {
        let doc = Document::parse_with_layout("Paragraph\n\n## Heading", 80).unwrap();
        let heading_line = doc.headings().first().expect("heading missing").line;
        let lines = doc.visible_lines(0, heading_line + 1);
        assert!(heading_line >= 2);
        assert_eq!(*lines[heading_line - 1].line_type(), LineType::Empty);
        assert_eq!(*lines[heading_line - 2].line_type(), LineType::Empty);
    }

    #[test]
    fn test_gfm_strikethrough() {
        let doc = parse("~~deleted~~").unwrap();
        // Should parse without error (content check would need styled spans)
        assert!(doc.line_count() > 0);
    }

    #[test]
    fn test_gfm_tasklist() {
        let doc = parse("- [x] Done\n- [ ] Todo").unwrap();
        assert!(doc.line_count() > 0);
    }

    #[test]
    fn test_gfm_table() {
        let doc = parse("| A | B |\n|---|---|\n| 1 | 2 |").unwrap();
        let lines = doc.visible_lines(0, 10);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(!table_lines.is_empty());
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("A") && l.content().contains("B"))
        );
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("1") && l.content().contains("2"))
        );
        assert!(table_lines.iter().any(|l| l.content().contains('│')));
        assert!(table_lines.iter().any(|l| l.content().contains("───┼───")));
    }

    #[test]
    fn test_gfm_table_preserves_cell_content() {
        let md = "| Very long heading | Value |\n|---|---:|\n| some really long content | 12345 |";
        let doc = Document::parse_with_layout(md, 24).unwrap();
        let lines = doc.visible_lines(0, 20);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("Very long heading"))
        );
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("some really long content"))
        );
    }

    #[test]
    fn test_gfm_table_with_emoji_preserves_cell_content() {
        let md =
            "| Feature | Status |\n|---|---|\n| Bold | ✅ Supported |\n| Italic | ✅ Supported |";
        let doc = Document::parse_with_layout(md, 28).unwrap();
        let lines = doc.visible_lines(0, 20);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("✅ Supported"))
        );
    }

    #[test]
    fn test_gfm_table_mixed_content_renders_each_row_separately() {
        let md = "| Feature | Status | Notes |\n|---------|--------|-------|\n| **Bold** | ✅ Supported | Works well |\n| *Italic* | ✅ Supported | Works well |\n| `Code` | ✅ Supported | Inline only |\n| ~~Strike~~ | ✅ Supported | GFM extension |\n| [Links](/) | ✅ Supported | Full support |";
        let doc = Document::parse_with_layout(md, 120).unwrap();
        let table_lines: Vec<_> = doc
            .visible_lines(0, 100)
            .into_iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .map(|l| l.content().to_string())
            .collect();

        assert_eq!(table_lines.len(), 7);
        assert!(table_lines.iter().all(|line| !line.contains('\n')));
        assert!(table_lines.iter().any(|line| line.contains("Bold")));
        assert!(table_lines.iter().any(|line| line.contains("Italic")));
        assert!(table_lines.iter().any(|line| line.contains("Code")));
        assert!(table_lines.iter().any(|line| line.contains("Strike")));
        assert!(table_lines.iter().any(|line| line.contains("Links")));
    }

    #[test]
    fn test_gfm_table_mixed_content_preserves_inline_styles_in_cells() {
        let md = "| Feature | Type |\n|---|---|\n| **Bold** | a |\n| *Italic* | b |\n| `Code` | c |\n| ~~Strike~~ | d |\n| [Links](/) | e |";
        let doc = Document::parse_with_layout(md, 120).unwrap();
        let table_rows: Vec<_> = doc
            .visible_lines(0, 50)
            .into_iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .filter(|l| !l.content().contains('┼'))
            .collect();

        assert!(table_rows.iter().any(|row| {
            row.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().strong))
        }));
        assert!(table_rows.iter().any(|row| {
            row.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().emphasis))
        }));
        assert!(table_rows.iter().any(|row| {
            row.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().code))
        }));
        assert!(table_rows.iter().any(|row| {
            row.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().strikethrough))
        }));
        assert!(table_rows.iter().any(|row| {
            row.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().link))
        }));
    }

    #[test]
    fn continuous_text_wraps_by_grapheme_with_styles_and_prefixes() {
        let style = InlineStyle {
            strong: true,
            ..InlineStyle::default()
        };
        let text = "中文👩‍💻e\u{301}连续长句";
        let wrapped = wrap_spans(&[InlineSpan::new(text.to_string(), style)], 7, "> ", "  ");
        assert_eq!(
            wrapped
                .iter()
                .map(|line| spans_to_string(line))
                .collect::<Vec<_>>(),
            ["> 中文", "  👩‍💻e\u{301}连", "  续长", "  句"]
        );
        for line in wrapped {
            assert_eq!(line[1].style(), style);
            assert!(display_width(&spans_to_string(&line)) <= 7);
        }
        let narrow = wrap_spans(&[InlineSpan::new("中文".into(), style)], 1, "", "");
        assert_eq!(narrow.len(), 2);
    }

    #[test]
    fn narrow_tables_keep_all_cells_and_wrapped_links() {
        let md = "前言\n\n| 标题 | 状态 |\n|---|---|\n| **中文**连续 | [这是链接](https://example.org) |";
        let doc = Document::parse_with_layout(md, 6).unwrap();
        let rows: Vec<_> = doc
            .visible_lines(0, 30)
            .into_iter()
            .filter(|line| *line.line_type() == LineType::Table)
            .collect();
        assert!(rows.iter().all(|line| display_width(line.content()) <= 6));
        assert!(rows.iter().any(|line| {
            line.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().strong))
        }));
        let text: String = rows.iter().map(|line| line.content()).collect();
        assert_eq!(text, "标题状态──────中文连续这是链接");
        assert_eq!(doc.links().len(), 2);
        for link in doc.links() {
            assert_eq!(doc.line_at(link.line).unwrap().content(), link.text);
            assert_eq!(link.url, "https://example.org");
        }
    }

    #[test]
    fn narrow_csv_wraps_cjk_without_clipping_the_last_column() {
        let doc = Document::parse_with_layout("```csv\n名字,状态\n中文长句,👩‍💻\n```", 5).unwrap();
        let lines = doc.visible_lines(0, 30);
        assert!(lines.iter().all(|line| display_width(line.content()) <= 5));
        let text: String = lines.iter().map(|line| line.content()).collect();
        assert_eq!(text, "名字状态─────中文长句👩‍💻");
    }

    #[test]
    fn mixed_link_wraps_with_and_without_spaces() {
        let doc =
            Document::parse_with_layout("[中文连续长句 end](https://example.org)", 6).unwrap();
        assert_eq!(doc.links().len(), 3);
        for link in doc.links() {
            assert_eq!(
                doc.line_at(link.line).unwrap().content().trim_end(),
                link.text
            );
        }
    }

    #[test]
    fn test_paragraph_wraps_to_width() {
        let md = "This is a long paragraph that should wrap at the specified width.";
        let doc = Document::parse_with_layout(md, 20).unwrap();
        let lines = doc.visible_lines(0, 100);

        let paragraph_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Paragraph)
            .collect();

        assert!(paragraph_lines.len() > 1);
        for line in paragraph_lines {
            assert!(unicode_width::UnicodeWidthStr::width(line.content()) <= 20);
        }
    }

    #[test]
    fn test_inline_styles_create_spans() {
        let md = "*em* **strong** `code` [link](https://example.com) ~~strike~~";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let paragraph = lines
            .iter()
            .find(|l| *l.line_type() == LineType::Paragraph)
            .expect("Paragraph line missing");
        let spans = paragraph.spans().expect("Inline spans missing");

        assert!(spans.iter().any(|s| s.style().emphasis));
        assert!(spans.iter().any(|s| s.style().strong));
        assert!(spans.iter().any(|s| s.style().code));
        assert!(spans.iter().any(|s| s.style().link));
        assert!(spans.iter().any(|s| s.style().strikethrough));
    }

    #[test]
    fn test_superscript_renders_with_unicode_digits() {
        let md = "E = mc^2^";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let paragraph = lines
            .iter()
            .find(|l| *l.line_type() == LineType::Paragraph)
            .expect("Paragraph line missing");
        assert!(paragraph.content().contains("²"));
    }

    #[test]
    fn test_subscript_renders_with_unicode_digits() {
        let md = "H~2~O";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let paragraph = lines
            .iter()
            .find(|l| *l.line_type() == LineType::Paragraph)
            .expect("Paragraph line missing");
        assert!(paragraph.content().contains("₂"));
    }

    #[test]
    fn test_subscript_falls_back_when_glyph_missing() {
        let md = "x~q~";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let paragraph = lines
            .iter()
            .find(|l| *l.line_type() == LineType::Paragraph)
            .expect("Paragraph line missing");
        assert!(paragraph.content().contains("_(q)"));
    }

    #[test]
    fn test_superscript_letters_and_symbols_render_unicode() {
        let md = "x^abc+()^";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let paragraph = lines
            .iter()
            .find(|l| *l.line_type() == LineType::Paragraph)
            .expect("Paragraph line missing");
        assert!(paragraph.content().contains("ᵃᵇᶜ⁺⁽⁾"));
    }

    #[test]
    fn test_footnote_reference_and_definition_render() {
        let md = "Alpha[^12]\n\n[^12]: Footnote text";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        assert!(lines.iter().any(|l| l.content().contains("Alpha¹²")));
        assert!(lines.iter().any(|l| l.content().contains("¹² ")));
        assert!(lines.iter().any(|l| l.content().contains("Footnote text")));
    }

    #[test]
    fn test_footnote_reference_falls_back_when_superscript_missing() {
        let md = "Alpha[^q]\n\n[^q]: Footnote text";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        assert!(lines.iter().any(|l| l.content().contains("[^q]")));
        assert!(
            lines
                .iter()
                .any(|l| l.content().contains("[^q] Footnote text"))
        );
    }

    #[test]
    fn test_footnote_reference_alpha_label_uses_plain_fallback() {
        let md = "Alpha[^n]\n\n[^n]: Footnote text";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        assert!(lines.iter().any(|l| l.content().contains("[^n]")));
        assert!(
            lines
                .iter()
                .any(|l| l.content().contains("[^n] Footnote text"))
        );
    }

    #[test]
    fn test_numeric_footnote_reference_renders_without_definition() {
        let md = "Here is a sentence with a footnote[^123].";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| l.content().contains("footnote¹²³.")));
    }

    #[test]
    fn test_footnote_without_definition_still_creates_link_ref() {
        // When comrak emits [^1] as plain text (no definition),
        // the text fallback renders it as superscript but should still create a LinkRef
        let md = "Here is a sentence with a footnote[^1].";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let footnote_links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url.starts_with("footnote:"))
            .collect();
        assert_eq!(
            footnote_links.len(),
            1,
            "text fallback should create a LinkRef for [^1]"
        );
        assert_eq!(footnote_links[0].text, "¹");
    }

    #[test]
    fn test_horizontal_rule_renders_subtle_line() {
        let md = "Alpha\n\n---\n\nBeta";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(lines.iter().any(|l| l.content() == "─────"));
    }

    #[test]
    fn test_image_caption_renders_only_when_image_height_known() {
        let md = "![Alt text](image.png)";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        assert!(!lines.iter().any(|l| l.content() == "Alt text"));

        let mut heights = HashMap::new();
        heights.insert("image.png".to_string(), 2);
        let doc = Document::parse_with_layout_and_image_heights(md, 80, &heights).unwrap();
        let lines = doc.visible_lines(0, 10);
        let image_idx = lines
            .iter()
            .position(|l| l.content().starts_with("[Image:"))
            .expect("image placeholder missing");
        assert!(image_idx > 0, "caption should be above image");
        assert_eq!(lines[image_idx - 1].content(), "    Alt text");
    }

    #[test]
    fn test_code_block_highlights_with_language() {
        let md = "```rust\nfn main() {}\n```";
        let mut doc = Document::parse_with_layout(md, 80).unwrap();
        doc.ensure_highlight_for_range(0..doc.line_count());
        let lines = doc.visible_lines(0, 10);
        let code_line = lines
            .iter()
            .find(|l| l.content().contains("fn main"))
            .expect("Code line missing");
        let spans = code_line.spans().expect("Expected code line spans");
        assert!(
            spans.iter().any(|s| s.style().fg.is_some()),
            "Expected highlighted code spans"
        );
    }

    #[test]
    fn test_code_block_is_plain_until_range_is_highlighted() {
        let md = "```rust\nfn main() {}\n```";
        let mut doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let code_line = lines
            .iter()
            .find(|l| l.content().contains("fn main"))
            .expect("Code line missing");
        let spans = code_line.spans().expect("Expected code line spans");
        assert!(
            spans.iter().all(|s| s.style().fg.is_none()),
            "Expected plain code before lazy highlighting"
        );

        doc.ensure_highlight_for_range(0..doc.line_count());
        let lines = doc.visible_lines(0, 10);
        let code_line = lines
            .iter()
            .find(|l| l.content().contains("fn main"))
            .expect("Code line missing");
        let spans = code_line.spans().expect("Expected code line spans");
        assert!(spans.iter().any(|s| s.style().fg.is_some()));
    }

    #[test]
    fn test_strip_front_matter_delimiters_handles_unix_and_windows_endings() {
        assert_eq!(
            super::strip_front_matter_delimiters("---\nfoo: 1\nbar: 2\n---\n"),
            "foo: 1\nbar: 2"
        );
        assert_eq!(
            super::strip_front_matter_delimiters("---\r\nfoo: 1\r\nbar: 2\r\n---\r\n"),
            "foo: 1\r\nbar: 2"
        );
        // Missing trailing blank line (comrak doesn't always include one).
        assert_eq!(
            super::strip_front_matter_delimiters("---\nfoo: 1\n---"),
            "foo: 1"
        );
    }

    #[test]
    fn test_front_matter_renders_as_yaml_code_block() {
        // Issue #51: YAML front matter delimited by `---` was rendered as two
        // horizontal rules with the keys/values bleeding through as paragraph
        // text. It should render as a single framed YAML code block.
        let md = "---\ntitle: My Document\nauthor: Jane\n---\n\n# Body\n";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);

        // No horizontal rules from the `---` delimiters.
        assert!(
            !lines
                .iter()
                .any(|l| *l.line_type() == LineType::HorizontalRule),
            "front matter delimiters should not render as horizontal rules"
        );

        // Front matter content appears inside a framed code block.
        let code_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::CodeBlock)
            .collect();
        assert!(
            code_lines.iter().any(|l| l.content().contains("title:")),
            "front matter title key should appear inside the code block"
        );
        assert!(
            code_lines.iter().any(|l| l.content().contains("author:")),
            "front matter author key should appear inside the code block"
        );

        // Frame should be labeled `yaml` so the language is visible to the user.
        let top = code_lines
            .first()
            .expect("code block should have a top border");
        assert!(
            top.content().contains(" yaml "),
            "front matter frame should be labeled `yaml`; got {:?}",
            top.content()
        );

        // The body content should not leak as paragraph text (regression check
        // for the original bug where keys appeared verbatim in the document).
        assert!(
            !lines.iter().any(|l| {
                *l.line_type() == LineType::Paragraph && l.content().contains("title: My Document")
            }),
            "front matter keys should not appear as paragraph text"
        );

        // The body heading after the front matter should still render.
        assert!(
            lines
                .iter()
                .any(|l| *l.line_type() == LineType::Heading(1) && l.content().contains("Body")),
            "heading after front matter should still render"
        );
    }

    #[test]
    fn test_horizontal_rule_in_body_still_renders_as_thematic_break() {
        // Detection is positional: `---` only counts as a front-matter opener
        // when it's the very first line of the file. A horizontal rule that
        // happens to sit in the middle of a document must still render as one.
        let md = "# Heading\n\nSome prose.\n\n---\n\nMore prose.\n";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 30);

        assert!(
            lines
                .iter()
                .any(|l| *l.line_type() == LineType::HorizontalRule),
            "mid-document `---` should still render as a horizontal rule"
        );
        // Nothing should leak into a code block from a mid-document rule.
        assert!(
            !lines.iter().any(|l| *l.line_type() == LineType::CodeBlock),
            "a horizontal rule should not be misread as front matter"
        );
    }

    #[test]
    fn test_dashes_after_blank_line_are_not_front_matter() {
        // If the document doesn't start with `---` on line 1 (e.g. there's a
        // blank line first), comrak will not treat it as front matter.
        let md = "\n---\nfoo: bar\n---\n\n# Body\n";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 30);
        assert!(
            !lines
                .iter()
                .any(|l| l.content().contains(" yaml ") && l.content().starts_with('┌')),
            "delimiters not at line 1 should NOT be parsed as front matter"
        );
    }

    #[test]
    fn test_unclosed_front_matter_falls_back_to_normal_parsing() {
        // Without a matching closing `---`, comrak's split function returns
        // None and we fall back to the default (thematic break + paragraphs).
        let md = "---\nfoo: bar\n\n# Heading\n";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 30);
        assert!(
            !lines
                .iter()
                .any(|l| l.content().contains(" yaml ") && l.content().starts_with('┌')),
            "front matter without a closing delimiter should not be detected"
        );
        assert!(
            lines.iter().any(|l| *l.line_type() == LineType::Heading(1)),
            "the heading should still render in the fallback path"
        );
    }

    #[test]
    fn test_code_block_renders_without_fence_markers() {
        let md = "```rust\nfn main() {}\n```";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);

        assert!(!lines.iter().any(|l| l.content().starts_with("```")));
        assert!(lines.iter().any(|l| l.content().contains(" rust ")));
    }

    #[test]
    fn test_code_block_renders_ascii_box() {
        let md = "```rust\nfn main() {}\n```";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let code_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::CodeBlock)
            .collect();

        assert!(code_lines.first().unwrap().content().starts_with('┌'));
        assert!(code_lines.first().unwrap().content().ends_with('┐'));
        assert!(code_lines.last().unwrap().content().starts_with('└'));
        assert!(code_lines.last().unwrap().content().ends_with('┘'));
        assert!(code_lines.iter().any(|l| l.content().starts_with("│ ")));
        let top_width =
            unicode_width::UnicodeWidthStr::width(code_lines.first().unwrap().content());
        for line in &code_lines {
            assert_eq!(
                unicode_width::UnicodeWidthStr::width(line.content()),
                top_width
            );
        }
    }

    #[test]
    fn test_code_block_uses_max_width_not_wrap_width() {
        // Regression for #55: a code block containing a line wider than the
        // user's --wrap-width should NOT be truncated. wrap_width controls
        // prose wrapping; code blocks should preserve their natural width up
        // to the terminal's available area.
        let long_line = "x".repeat(100);
        let md = format!("```\n{long_line}\n```");
        let doc = Document::parse_with_widths(&md, 80, 120).unwrap();
        let lines = doc.visible_lines(0, 10);
        let body_line = lines
            .iter()
            .find(|l| l.content().contains("xx"))
            .expect("code body line missing");
        let content = body_line.content();
        let stripped = content
            .strip_prefix("│ ")
            .and_then(|s| s.strip_suffix(" │"))
            .map(str::trim_end)
            .expect("code line should have │ borders");
        let x_count = stripped.chars().filter(|c| *c == 'x').count();
        assert_eq!(
            x_count, 100,
            "expected all 100 x's preserved; got {x_count} in {stripped:?}"
        );
    }

    #[test]
    fn test_code_block_clips_to_max_width_when_line_exceeds_terminal() {
        // When even the terminal width can't fit the line, content is clipped
        // to max_width - 2 (just leaving room for the left `│ `). The right
        // border and trailing padding overflow past max_width and get
        // clipped by the terminal; the missing right `│` is the visual cue.
        let long_line = "x".repeat(200);
        let md = format!("```\n{long_line}\n```");
        let doc = Document::parse_with_widths(&md, 80, 100).unwrap();
        let lines = doc.visible_lines(0, 10);
        let body_line = lines
            .iter()
            .find(|l| l.content().contains("xx"))
            .expect("code body line missing");
        let stripped = body_line
            .content()
            .strip_prefix("│ ")
            .and_then(|s| s.strip_suffix(" │"))
            .map(str::trim_end)
            .expect("code line should have │ borders");
        let x_count = stripped.chars().filter(|c| *c == 'x').count();
        assert_eq!(
            x_count, 98,
            "expected line truncated to max_width-2=98; got {x_count}"
        );
    }

    #[test]
    fn test_code_block_has_right_padding_inside_frame() {
        let md = "```rust\nlet x = 1;\n```";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let code_line = lines
            .iter()
            .find(|l| l.content().contains("let x = 1;"))
            .expect("code line missing");
        assert!(
            code_line.content().contains("   │"),
            "expected at least a few spaces of right padding before border"
        );
    }

    #[test]
    fn test_ordered_list_marker() {
        let md = "1. First item\n2. Second item";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::ListItem(1))
            .collect();

        assert!(list_lines[0].content().starts_with("1. "));
        assert!(list_lines[1].content().starts_with("2. "));
    }

    #[test]
    fn test_list_wraps_with_hanging_indent() {
        let md = "1. This is a long list item that should wrap to the next line.";
        let doc = Document::parse_with_layout(md, 20).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::ListItem(1))
            .collect();

        assert!(list_lines.len() > 1);
        assert!(list_lines[0].content().starts_with("1. "));
        assert!(list_lines[1].content().starts_with("   "));
    }

    #[test]
    fn test_unordered_list_uses_bullet_character() {
        let md = "* Item";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_line = lines
            .iter()
            .find(|l| *l.line_type() == LineType::ListItem(1))
            .expect("List line missing");

        assert!(list_line.content().starts_with("• "));
    }

    #[test]
    fn test_nested_list_indents_children() {
        let md = "- Parent\n  - Child";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| matches!(l.line_type(), LineType::ListItem(_)))
            .collect();

        assert!(list_lines[0].content().starts_with("• "));
        assert!(list_lines[1].content().starts_with("  • "));
    }

    #[test]
    fn test_list_item_with_multiple_paragraphs_has_blank_line() {
        let md = "- First paragraph\n\n  Second paragraph";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::ListItem(1))
            .collect();

        assert!(list_lines.len() >= 3);
        assert_eq!(list_lines[1].content(), "");
    }

    #[test]
    fn test_list_has_trailing_blank_line() {
        let md = "- One\n- Two\n\nAfter";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        let after_idx = lines
            .iter()
            .position(|l| l.content().contains("After"))
            .expect("After line missing");
        assert!(after_idx > 0);
        assert_eq!(lines[after_idx - 1].content(), "");
    }

    #[test]
    fn test_task_list_marker() {
        let md = "- [x] Done\n- [ ] Todo";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::ListItem(1))
            .collect();

        assert!(list_lines[0].content().starts_with("✓ "));
        assert!(list_lines[1].content().starts_with("□ "));
    }

    #[test]
    fn test_ordered_list_alignment_for_two_digits() {
        let md = "9. Ninth\n10. Tenth";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::ListItem(1))
            .collect();

        assert!(list_lines[0].content().starts_with(" 9. "));
        assert!(list_lines[1].content().starts_with("10. "));
    }

    #[test]
    fn test_nested_task_list_markers_indent() {
        let md = "- [x] Parent\n  - [ ] Child";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| matches!(l.line_type(), LineType::ListItem(_)))
            .collect();

        assert!(list_lines[0].content().starts_with("✓ "));
        assert!(list_lines[1].content().starts_with("  □ "));
    }

    #[test]
    fn test_task_list_parent_does_not_inline_children() {
        let md = "- [x] Main task completed\n  - [x] Subtask 1 done\n  - [ ] Subtask 2 pending";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 10);
        let list_lines: Vec<_> = lines
            .iter()
            .filter(|l| matches!(l.line_type(), LineType::ListItem(_)))
            .collect();

        assert!(list_lines[0].content().contains("Main task completed"));
        assert!(!list_lines[0].content().contains("Subtask"));
    }

    #[test]
    fn test_csv_code_block_renders_as_table() {
        let md = "```csv\nName,Age,City\nAlice,30,NYC\nBob,25,LA\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            !table_lines.is_empty(),
            "CSV block should render as Table lines"
        );
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("Name") && l.content().contains("Age")),
            "Header row should contain column names"
        );
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("Alice") && l.content().contains("30")),
            "Data rows should be present"
        );
    }

    #[test]
    fn test_csv_code_block_has_header_divider() {
        let md = "```csv\nA,B\n1,2\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 10);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines.iter().any(|l| l.content().contains("┼")),
            "CSV table should have a header divider with ┼"
        );
    }

    #[test]
    fn test_csv_code_block_not_rendered_as_code_block() {
        let md = "```csv\nX,Y\n1,2\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 10);
        let code_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::CodeBlock)
            .collect();
        assert!(
            code_lines.is_empty(),
            "CSV block should not render as CodeBlock lines"
        );
    }

    #[test]
    fn test_csv_code_block_preserves_cell_content() {
        let md =
            "```csv\nVery Long Column Name,Another Long Name\nsome really long content,12345\n```";
        let doc = Document::parse_with_layout(md, 30).unwrap();
        let lines = doc.visible_lines(0, 20);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("Very Long Column Name"))
        );
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("some really long content"))
        );
    }

    #[test]
    fn test_csv_with_quoted_fields() {
        let md = "```csv\nName,Description\nAlice,\"Has a, comma\"\nBob,\"Simple\"\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines
                .iter()
                .any(|l| l.content().contains("Has a, comma")),
            "Quoted CSV fields with commas should be handled correctly"
        );
    }

    #[test]
    fn test_csv_empty_block_renders_nothing() {
        let md = "```csv\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 10);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            table_lines.is_empty(),
            "Empty CSV block should not render table lines"
        );
    }

    #[test]
    fn test_csv_single_column() {
        let md = "```csv\nName\nAlice\nBob\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 10);
        let table_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table)
            .collect();
        assert!(
            !table_lines.is_empty(),
            "Single-column CSV should render as table"
        );
        assert!(
            table_lines.iter().any(|l| l.content().contains("Name")),
            "Header should be present"
        );
        assert!(
            table_lines.iter().any(|l| l.content().contains("Alice")),
            "Data rows should be present"
        );
    }

    #[test]
    fn test_csv_large_file_renders_all_rows() {
        let mut md = String::from("```csv\nID,Value\n");
        for i in 0..200 {
            md.push_str(&format!("{},{}\n", i, i * 10));
        }
        md.push_str("```");
        let doc = parse(&md).unwrap();
        let lines = doc.visible_lines(0, 500);
        let data_rows: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Table && !l.content().contains('┼'))
            .collect();
        // 1 header + 200 data rows = 201 total non-divider table lines
        assert_eq!(data_rows.len(), 201, "All CSV rows should be rendered");
    }

    #[test]
    fn test_csv_large_file_pages_via_viewport() {
        let mut md = String::from("```csv\nID,Value\n");
        for i in 0..200 {
            md.push_str(&format!("{},{}\n", i, i * 10));
        }
        md.push_str("```");
        let doc = parse(&md).unwrap();
        // Simulate viewport paging: first page
        let page1 = doc.visible_lines(0, 10);
        assert_eq!(page1.len(), 10);
        // Later page
        let page2 = doc.visible_lines(100, 10);
        assert_eq!(page2.len(), 10);
        assert_ne!(page1[0].content(), page2[0].content());
    }

    #[test]
    fn test_non_csv_code_block_unchanged() {
        let md = "```rust\nfn main() {}\n```";
        let doc = parse(md).unwrap();
        let lines = doc.visible_lines(0, 10);
        let code_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::CodeBlock)
            .collect();
        assert!(
            !code_lines.is_empty(),
            "Non-CSV code blocks should still render as CodeBlock"
        );
    }

    #[test]
    fn test_mermaid_code_block_stored_as_mermaid_source() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let doc = parse(md).unwrap();
        assert_eq!(doc.mermaid_sources().len(), 1);
        let source = doc.mermaid_sources().values().next().unwrap();
        assert!(source.contains("graph TD"));
        assert!(source.contains("A --> B"));
    }

    #[test]
    fn test_non_mermaid_code_block_not_in_mermaid_sources() {
        let md = "```rust\nfn main() {}\n```";
        let doc = parse(md).unwrap();
        assert!(doc.mermaid_sources().is_empty());
    }

    #[test]
    fn test_mermaid_block_renders_as_image_when_flag_set() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let doc = Document::parse_with_mermaid_images(md, 80).unwrap();
        assert_eq!(doc.images().len(), 1);
        assert!(doc.images()[0].src.starts_with("mermaid://"));
        // Should still have the source stored
        assert_eq!(doc.mermaid_sources().len(), 1);
    }

    #[test]
    fn test_mermaid_block_stays_as_code_without_flag() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        // No image entries for mermaid without the flag
        assert!(doc.images().is_empty());
        // Still stored as mermaid source
        assert_eq!(doc.mermaid_sources().len(), 1);
        // Rendered as code block lines
        let lines = doc.visible_lines(0, 20);
        assert!(lines.iter().any(|l| *l.line_type() == LineType::CodeBlock));
    }

    #[test]
    fn test_mermaid_image_placeholder_text() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let doc = Document::parse_with_mermaid_images(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        assert!(
            lines
                .iter()
                .any(|l| l.content().contains("[Image: mermaid diagram]"))
        );
    }

    #[test]
    fn test_mermaid_block_falls_back_to_code_when_in_failed_set() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let mermaid_source = "graph TD\n    A --> B";
        let mut failed = HashSet::new();
        failed.insert(mermaid_source.to_string());
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                mermaid_as_images: true,
                failed_mermaid_srcs: &failed,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        // Should NOT have an image placeholder
        assert!(doc.images().is_empty());
        // Should render as code block lines
        let lines = doc.visible_lines(0, 20);
        assert!(lines.iter().any(|l| *l.line_type() == LineType::CodeBlock));
        // Should still store the mermaid source
        assert_eq!(doc.mermaid_sources().len(), 1);
    }

    #[test]
    fn test_mermaid_block_renders_as_image_when_not_in_failed_set() {
        let md = "```mermaid\ngraph TD\n    A --> B\n```";
        let failed = HashSet::new(); // empty set
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                mermaid_as_images: true,
                failed_mermaid_srcs: &failed,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        // Should have an image placeholder
        assert_eq!(doc.images().len(), 1);
        assert!(doc.images()[0].src.starts_with("mermaid://"));
    }

    #[test]
    fn test_numeric_footnote_reference_link_uses_rendered_text() {
        let md = "See this[^1].\n\n[^1]: A footnote.";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        // The rendered text uses superscript "¹", so the LinkRef text must match
        let footnote_links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url.starts_with("footnote:"))
            .collect();
        assert!(!footnote_links.is_empty(), "should have a footnote link");
        let link = &footnote_links[0];
        assert_eq!(
            link.text, "¹",
            "LinkRef text should be the rendered superscript, not [^1]"
        );
    }

    #[test]
    fn test_footnote_definition_contains_link_refs() {
        let md = "Alpha[^1]\n\n[^1]: See [example](https://example.com) for details.";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let url_links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://example.com")
            .collect();
        assert_eq!(
            url_links.len(),
            1,
            "link inside footnote definition should be registered"
        );
        assert_eq!(url_links[0].text, "example");
    }

    #[test]
    fn test_list_item_contains_link_refs() {
        let md = "- Visit [Rust](https://rust-lang.org) for more\n- No link here";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://rust-lang.org")
            .collect();
        assert_eq!(links.len(), 1, "link inside list item should be registered");
        assert_eq!(links[0].text, "Rust");
        // The link line should match a line that actually contains "Rust"
        let line_content = doc.line_at(links[0].line).unwrap().content();
        assert!(
            line_content.contains("Rust"),
            "link line {} should contain 'Rust', got: {line_content}",
            links[0].line
        );
    }

    #[test]
    fn test_blockquote_contains_link_refs() {
        let md = "> Check [docs](https://docs.rs) for details";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://docs.rs")
            .collect();
        assert_eq!(
            links.len(),
            1,
            "link inside blockquote should be registered"
        );
        assert_eq!(links[0].text, "docs");
        let line_content = doc.line_at(links[0].line).unwrap().content();
        assert!(
            line_content.contains("docs"),
            "link line {} should contain 'docs', got: {line_content}",
            links[0].line
        );
    }

    #[test]
    fn test_table_contains_link_refs() {
        let md = "| Name | Link |\n|------|------|\n| Foo | [Bar](https://bar.com) |";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://bar.com")
            .collect();
        assert_eq!(
            links.len(),
            1,
            "link inside table cell should be registered"
        );
        assert_eq!(links[0].text, "Bar");
        let line_content = doc.line_at(links[0].line).unwrap().content();
        assert!(
            line_content.contains("Bar"),
            "link line {} should contain 'Bar', got: {line_content}",
            links[0].line
        );
    }

    #[test]
    fn test_task_item_contains_link_refs() {
        let md = "- [ ] Read [guide](https://guide.com)\n- [x] Done";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://guide.com")
            .collect();
        assert_eq!(links.len(), 1, "link inside task item should be registered");
        assert_eq!(links[0].text, "guide");
        let line_content = doc.line_at(links[0].line).unwrap().content();
        assert!(
            line_content.contains("guide"),
            "link line {} should contain 'guide', got: {line_content}",
            links[0].line
        );
    }

    #[test]
    fn test_heading_contains_link_refs() {
        let md = "# Title with [link](https://heading.com)";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://heading.com")
            .collect();
        assert_eq!(links.len(), 1, "link inside heading should be registered");
        assert_eq!(links[0].text, "link");
        let line_content = doc.line_at(links[0].line).unwrap().content();
        assert!(
            line_content.contains("link"),
            "link line {} should contain 'link', got: {line_content}",
            links[0].line
        );
    }

    #[test]
    fn test_code_styled_link_text_uses_rendered_label_for_line_fixup() {
        let md = "See [`fixes/README.md`](fixes/README.md) for details.";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let link = doc
            .links()
            .iter()
            .find(|l| l.url == "fixes/README.md")
            .expect("link should be collected");

        assert_eq!(
            link.text, "fixes/README.md",
            "link text should match rendered label without markdown backticks"
        );
        let line_content = doc.line_at(link.line).unwrap().content();
        assert!(
            line_content.contains("fixes/README.md"),
            "link line {} should contain rendered text, got: {line_content}",
            link.line
        );
    }

    #[test]
    fn test_nested_blockquote_contains_link_refs() {
        let md = "> > See [inner](https://inner.com)";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://inner.com")
            .collect();
        assert_eq!(
            links.len(),
            1,
            "link inside nested blockquote should be registered"
        );
        assert_eq!(links[0].text, "inner");
    }

    // Issue 2: fixup_link_lines with duplicate link text
    #[test]
    fn test_duplicate_link_text_assigned_to_correct_wrapped_lines() {
        // Two links both labelled "here" in a paragraph, narrow width forces
        // the second "here" onto a different wrapped line.
        let md = "Click [here](https://first.com) for the first thing, then click [here](https://second.com) for second.";
        let doc = Document::parse_with_layout(md, 35).unwrap();
        let first: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://first.com")
            .collect();
        let second: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://second.com")
            .collect();
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);

        // Verify they actually ended up on different rendered lines
        // (the wrap at 35 chars should separate them)
        let line_first = doc.line_at(first[0].line).unwrap().content();
        let line_second = doc.line_at(second[0].line).unwrap().content();

        // Both lines must contain the link text
        assert!(
            line_first.contains("here"),
            "first link at line {} should contain 'here': {line_first:?}",
            first[0].line
        );
        assert!(
            line_second.contains("here"),
            "second link at line {} should contain 'here': {line_second:?}",
            second[0].line
        );

        // The second link must NOT be assigned to the same line as the first
        // if the text is actually on a different rendered line
        assert_ne!(
            first[0].line, second[0].line,
            "duplicate 'here' links should be on different lines after wrapping \
             (first line: {line_first:?}, second line: {line_second:?})"
        );
    }

    // Issue: link text wrapping across lines should create clickable regions on each line
    #[test]
    fn test_wrapped_link_text_creates_link_refs_on_each_line() {
        // A link whose text is long enough to wrap across two rendered lines.
        // At width 25, "click here for more details" should wrap.
        let md = "Go [click here for more details](https://example.com) now.";
        let doc = Document::parse_with_layout(md, 25).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://example.com")
            .collect();

        // There should be link refs on BOTH wrapped lines so clicking
        // either line follows the link.
        assert!(
            links.len() >= 2,
            "wrapped link should produce link refs on each spanned line, got {} link(s): {:?}",
            links.len(),
            links
        );

        // Each link ref's text should be found on its respective line
        for link in &links {
            let line_content = doc.line_at(link.line).unwrap().content();
            assert!(
                line_content.contains(&link.text),
                "link text {:?} should appear on line {} ({:?})",
                link.text,
                link.line,
                line_content
            );
        }

        // The links should be on different lines
        let lines: Vec<_> = links.iter().map(|l| l.line).collect();
        let unique_lines: std::collections::HashSet<_> = lines.iter().collect();
        assert!(
            unique_lines.len() >= 2,
            "wrapped link refs should span multiple lines, got lines: {:?}",
            lines
        );
    }

    // Issue 3: links in lists inside blockquotes
    #[test]
    fn test_blockquote_list_contains_link_refs() {
        let md = "> - Visit [Rust](https://rust-lang.org) today";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://rust-lang.org")
            .collect();
        assert_eq!(
            links.len(),
            1,
            "link inside list in blockquote should be registered"
        );
        assert_eq!(links[0].text, "Rust");
    }

    #[test]
    fn test_wrapped_link_in_blockquote_is_clickable_on_each_line() {
        // A link inside a blockquote whose text wraps across two lines.
        // The blockquote prefix ("  │ ") must not break link detection.
        let md = "> Visit [click here for more details](https://example.com) for info.";
        let doc = Document::parse_with_layout(md, 30).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://example.com")
            .collect();

        assert!(
            links.len() >= 2,
            "wrapped link in blockquote should produce link refs on each spanned line, \
             got {} link(s): {:?}",
            links.len(),
            links
        );

        for link in &links {
            let line_content = doc.line_at(link.line).unwrap().content();
            assert!(
                line_content.contains(&link.text),
                "link text {:?} should appear on line {} ({:?})",
                link.text,
                link.line,
                line_content
            );
        }
    }

    #[test]
    fn test_wrapped_link_spanning_three_lines() {
        // A very long link text that wraps across 3 lines at narrow width.
        let md = "A [one two three four five six seven eight](https://example.com) end.";
        let doc = Document::parse_with_layout(md, 15).unwrap();
        let links: Vec<_> = doc
            .links()
            .iter()
            .filter(|l| l.url == "https://example.com")
            .collect();

        assert!(
            links.len() >= 3,
            "link spanning 3+ lines should produce 3+ link refs, got {}: {:?}",
            links.len(),
            links
        );

        for link in &links {
            let line_content = doc.line_at(link.line).unwrap().content();
            assert!(
                line_content.contains(&link.text),
                "link text {:?} should appear on line {} ({:?})",
                link.text,
                link.line,
                line_content
            );
        }
    }

    #[test]
    fn test_html_img_tag_renders_as_image_placeholder() {
        let md = r#"<img src="photo.png" alt="A photo">"#;
        let doc = Document::parse(md).unwrap();
        let image_lines: Vec<_> = (0..doc.line_count())
            .filter_map(|i| doc.line_at(i))
            .filter(|l| *l.line_type() == LineType::Image)
            .collect();
        assert!(
            !image_lines.is_empty(),
            "HTML <img> tag should produce Image lines"
        );
        assert!(
            image_lines[0].content().contains("[Image:"),
            "Image placeholder should contain [Image: prefix, got: {}",
            image_lines[0].content()
        );
    }

    #[test]
    fn test_html_img_tag_populates_image_refs() {
        let md = r#"<img src="photo.png" alt="A photo">"#;
        let doc = Document::parse(md).unwrap();
        assert!(
            !doc.images().is_empty(),
            "HTML <img> tag should register an image ref"
        );
        assert_eq!(doc.images()[0].src, "photo.png");
        assert_eq!(doc.images()[0].alt, "A photo");
    }

    #[test]
    fn test_html_img_without_alt_uses_src() {
        let md = r#"<img src="diagram.svg">"#;
        let doc = Document::parse(md).unwrap();
        let image_lines: Vec<_> = (0..doc.line_count())
            .filter_map(|i| doc.line_at(i))
            .filter(|l| *l.line_type() == LineType::Image)
            .collect();
        assert!(!image_lines.is_empty());
        assert!(
            image_lines[0].content().contains("diagram.svg"),
            "Should use src as fallback label"
        );
    }

    #[test]
    fn test_html_img_centered_with_div() {
        let md = r#"<div align="center"><img src="logo.png" alt="Logo"></div>"#;
        let doc = Document::parse(md).unwrap();
        assert!(
            !doc.images().is_empty(),
            "Centered HTML <img> inside <div> should register an image ref"
        );
        assert_eq!(doc.images()[0].src, "logo.png");
    }

    #[test]
    fn test_extract_html_images_basic() {
        let results = extract_html_images(r#"<img src="a.png" alt="desc">"#);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "a.png");
        assert_eq!(results[0].1, "desc");
    }

    #[test]
    fn test_extract_html_images_no_alt() {
        let results = extract_html_images(r#"<img src="b.png">"#);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "b.png");
        assert_eq!(results[0].1, "");
    }

    #[test]
    fn test_extract_html_images_single_quotes() {
        let results = extract_html_images("<img src='c.png' alt='hello'>");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "c.png");
        assert_eq!(results[0].1, "hello");
    }

    #[test]
    fn test_extract_html_images_multiple() {
        let html = r#"<img src="a.png"><br><img src="b.png" alt="B">"#;
        let results = extract_html_images(html);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].0, "a.png");
        assert_eq!(results[1].0, "b.png");
        assert_eq!(results[1].1, "B");
    }

    #[test]
    fn test_extract_html_images_self_closing() {
        let results = extract_html_images(r#"<img src="d.png" />"#);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].0, "d.png");
    }

    #[test]
    fn test_extract_html_attr_missing() {
        assert!(extract_html_attr(r#"<img src="a.png">"#, "alt").is_none());
    }

    #[test]
    fn test_extract_html_no_img_tag() {
        let results = extract_html_images(r#"<div class="foo">hello</div>"#);
        assert!(results.is_empty());
    }

    /// Test the exact example from issue #11: an `<img>` nested inside a
    /// styled `<div>` block, which is a common pattern in GitHub READMEs.
    #[test]
    fn test_html_img_in_styled_div_issue_11() {
        let md = r#"<div style="text-align: center;">
  <img src="Emacs-rust-eglot-markdown.png" height=800>
</div>"#;
        let doc = Document::parse(md).unwrap();
        assert!(
            !doc.images().is_empty(),
            "Should extract <img> nested inside a styled <div>"
        );
        assert_eq!(doc.images()[0].src, "Emacs-rust-eglot-markdown.png");

        let image_lines: Vec<_> = (0..doc.line_count())
            .filter_map(|i| doc.line_at(i))
            .filter(|l| *l.line_type() == LineType::Image)
            .collect();
        assert!(
            !image_lines.is_empty(),
            "Should render an image placeholder line"
        );
        assert!(
            image_lines[0]
                .content()
                .contains("Emacs-rust-eglot-markdown.png")
        );
    }

    // --- Math tests ---

    #[test]
    fn test_inline_math_produces_styled_span() {
        let md = "The value $x^2$ is positive.";
        let doc = Document::parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        // Should find a span with math: true
        let has_math_span = lines.iter().any(|l| {
            l.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().math))
        });
        assert!(
            has_math_span,
            "inline $x^2$ should produce a math-styled span"
        );
    }

    #[test]
    fn test_inline_math_unicode_conversion() {
        let md = r"The value $\alpha$ is greek.";
        let doc = Document::parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let text: String = lines.iter().map(|l| l.content().to_string()).collect();
        assert!(
            text.contains('α'),
            "inline \\alpha should be converted to Unicode α, got: {text}"
        );
    }

    #[test]
    fn test_display_math_renders_as_image_when_flag_set() {
        let md = "$$E = mc^2$$";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert!(
            !doc.images().is_empty(),
            "display math with math_as_images=true should produce ImageRef"
        );
        assert!(doc.images()[0].src.starts_with("math://"));
    }

    #[test]
    fn test_display_math_renders_as_text_block_without_flag() {
        let md = "$$E = mc^2$$";
        let doc = Document::parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let has_math_line = lines.iter().any(|l| *l.line_type() == LineType::Math);
        assert!(
            has_math_line,
            "display math without flag should produce LineType::Math lines"
        );
    }

    #[test]
    fn test_math_code_fence_as_image() {
        let md = "```math\nE = mc^2\n```";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert!(
            !doc.images().is_empty(),
            "```math with flag should produce ImageRef"
        );
        assert!(doc.images()[0].src.starts_with("math://"));
    }

    #[test]
    fn test_math_code_fence_as_text() {
        let md = "```math\nE = mc^2\n```";
        let doc = Document::parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let has_math_line = lines.iter().any(|l| *l.line_type() == LineType::Math);
        assert!(
            has_math_line,
            "```math without flag should produce LineType::Math lines"
        );
    }

    #[test]
    fn test_math_code_inline() {
        // $`x^2`$ is "code math" syntax
        let md = "The value $`x^2`$ is positive.";
        let doc = Document::parse(md).unwrap();
        let lines = doc.visible_lines(0, 20);
        let has_math_span = lines.iter().any(|l| {
            l.spans()
                .is_some_and(|spans| spans.iter().any(|s| s.style().math))
        });
        assert!(
            has_math_span,
            "code math $`x^2`$ should produce a math-styled span"
        );
    }

    #[test]
    fn test_math_in_heading_text_extraction() {
        let md = "# Title $x$";
        let doc = Document::parse(md).unwrap();
        let headings = doc.headings();
        assert!(!headings.is_empty());
        assert!(
            headings[0].text.contains('x'),
            "heading text should include math content"
        );
    }

    #[test]
    fn test_math_source_stored() {
        let md = "$$E = mc^2$$";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert!(
            !doc.math_sources().is_empty(),
            "math_sources should have an entry for display math"
        );
    }

    #[test]
    fn test_math_falls_back_when_in_failed_set() {
        let md = "$$E = mc^2$$";
        let mut failed = HashSet::new();
        failed.insert("E = mc^2".to_string());
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                failed_math_srcs: &failed,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        // Should NOT have an image placeholder since source is in failed set
        assert!(
            doc.images().is_empty(),
            "failed math source should not produce ImageRef"
        );
        // Should still have LineType::Math text block
        let lines = doc.visible_lines(0, 20);
        let has_math_line = lines.iter().any(|l| *l.line_type() == LineType::Math);
        assert!(
            has_math_line,
            "failed math should fall through to text block"
        );
    }

    #[test]
    fn test_inline_math_as_image_splits_paragraph() {
        // Paragraph with inline math should split into text + image + text
        let md = "Before $x^2$ after.";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                no_inline_math: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        // Should have an image placeholder for the inline math
        assert!(
            !doc.images().is_empty(),
            "inline math with no_inline_math=true should produce ImageRef"
        );
        assert!(doc.images()[0].src.starts_with("math://"));
        // Should have paragraph lines for text before and after the math
        let lines = doc.visible_lines(0, 20);
        let para_lines: Vec<_> = lines
            .iter()
            .filter(|l| *l.line_type() == LineType::Paragraph)
            .collect();
        assert!(
            para_lines.len() >= 2,
            "should have paragraph lines for text before and after math, got {}",
            para_lines.len()
        );
    }

    #[test]
    fn test_inline_math_as_image_disabled_uses_unicode() {
        // With no_inline_math=false, inline math should remain as Unicode text
        let md = r"The value $\alpha$ is greek.";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        // Should NOT have any image placeholders
        assert!(
            doc.images().is_empty(),
            "inline math with no_inline_math=false should not produce ImageRef"
        );
        // Should have inline Unicode text
        let lines = doc.visible_lines(0, 20);
        let text: String = lines.iter().map(|l| l.content().to_string()).collect();
        assert!(
            text.contains('α'),
            "inline math should be Unicode text when no_inline_math=false, got: {text}"
        );
    }

    #[test]
    fn test_inline_math_as_image_in_list() {
        let md = "- Item with $x^2$ math";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                no_inline_math: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert!(
            !doc.images().is_empty(),
            "inline math in list item with no_inline_math=true should produce ImageRef"
        );
        assert!(doc.images()[0].src.starts_with("math://"));
    }

    #[test]
    fn test_inline_math_multiple_in_paragraph() {
        let md = "First $a$ then $b$ last.";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                no_inline_math: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert_eq!(
            doc.images().len(),
            2,
            "two inline math expressions should produce two ImageRefs, got {}",
            doc.images().len()
        );
        assert!(doc.images()[0].src.starts_with("math://"));
        assert!(doc.images()[1].src.starts_with("math://"));
    }

    #[test]
    fn test_inline_math_as_image_preserves_links() {
        // Hyperlinks in paragraphs with inline math must remain clickable.
        let md = "See [the paper](https://example.com) for proof that $x^2 > 0$.";
        let doc = Document::parse_with_all_options_and_failures(
            md,
            80,
            &HashMap::new(),
            &DiagramRenderOpts {
                math_as_images: true,
                no_inline_math: true,
                ..DiagramRenderOpts::default()
            },
        )
        .unwrap();
        assert!(
            !doc.links().is_empty(),
            "links in paragraph with inline math should be collected"
        );
        assert_eq!(doc.links()[0].url, "https://example.com");
    }

    #[test]
    fn test_inline_math_before_display_math_counts_as_leading_text() {
        // Inline math $x$ before display math $$y$$ should be treated as
        // leading text, not silently dropped.
        let md = "$x$ then\n\n$$y$$";
        let doc = Document::parse_with_layout(md, 80).unwrap();
        let lines = doc.visible_lines(0, 20);
        let has_x = lines.iter().any(|l| l.content().contains('x'));
        assert!(
            has_x,
            "inline math $x$ before display math should be visible"
        );
    }
}
