use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Padding, Paragraph};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::Model;
use crate::document::LineType;

/// Visual width of a tab character in the editor.
pub const EDITOR_TAB_WIDTH: usize = 4;

/// Expand `\t` characters in `text` to spaces, advancing to the next
/// `EDITOR_TAB_WIDTH` tab stop. Tracks running visual column so callers can
/// chain segments (e.g. before/after cursor).
///
/// Returns the expanded string and the ending visual column.
pub fn expand_tabs(text: &str, start_col: usize) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut col = start_col;
    for grapheme in text.graphemes(true) {
        if grapheme == "\t" {
            let n = EDITOR_TAB_WIDTH - (col % EDITOR_TAB_WIDTH);
            for _ in 0..n {
                out.push(' ');
            }
            col += n;
        } else {
            out.push_str(grapheme);
            col += grapheme.width();
        }
    }
    (out, col)
}

/// Visual column reached after rendering `text` starting from `start_col`.
pub fn visual_col_after(text: &str, start_col: usize) -> usize {
    expand_tabs(text, start_col).1
}

// A byte offset inside a cluster highlights the whole grapheme.
fn split_editor_cursor(line: &str, byte: usize) -> (&str, &str, &str) {
    for (start, grapheme) in line.grapheme_indices(true) {
        let end = start + grapheme.len();
        if byte < end {
            return (&line[..start], grapheme, &line[end..]);
        }
    }
    (line, " ", "")
}

#[test]
fn editor_cursor_and_tab_stops_preserve_graphemes() {
    let line = "e\u{301}👩‍💻\tx";
    assert_eq!(split_editor_cursor(line, 1), ("", "e\u{301}", "👩‍💻\tx"));
    for byte in "e\u{301}".len().."e\u{301}👩‍💻".len() {
        assert_eq!(split_editor_cursor(line, byte), ("e\u{301}", "👩‍💻", "\tx"));
    }
    assert_eq!(split_editor_cursor(line, line.len()), (line, " ", ""));
    assert_eq!(expand_tabs(line, 0), ("e\u{301}👩‍💻 x".to_owned(), 5));
    assert_eq!(visual_col_after("\tx", 3), 5);
}

use super::{
    DOC_WIDTH_PERCENT, DOCUMENT_LEFT_PADDING, TOC_WIDTH_PERCENT, images, overlays, status,
};

pub fn split_main_columns(area: Rect) -> std::rc::Rc<[Rect]> {
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(TOC_WIDTH_PERCENT),
            Constraint::Percentage(DOC_WIDTH_PERCENT),
        ])
        .split(area)
}

pub fn document_content_width(total_width: u16, toc_visible: bool) -> u16 {
    let area = Rect::new(0, 0, total_width, 1);
    let doc_width = if toc_visible {
        split_main_columns(area)
            .get(1)
            .map_or(total_width, |r| r.width)
    } else {
        total_width
    };
    super::reading_area(Rect::new(0, 0, doc_width, 1))
        .width
        .saturating_sub(DOCUMENT_LEFT_PADDING)
        .max(1)
}

/// Render the complete UI.
pub fn render(model: &mut Model, frame: &mut Frame) {
    let area = frame.area();

    if model.editor_mode {
        render_editor(model, frame, area);
        return;
    }

    if model.toc_visible {
        // Split into TOC and document (always yields exactly 2 chunks)
        let chunks = split_main_columns(area);
        if let (Some(&toc_area), Some(&doc_area)) = (chunks.first(), chunks.get(1)) {
            render_toc(model, frame, toc_area);
            render_document(model, frame, doc_area);
        } else {
            render_document(model, frame, area);
        }
    } else {
        render_document(model, frame, area);
    }

    if model.help_visible {
        overlays::render_help_overlay(model, frame, area);
    } else if model.link_picker_active() {
        overlays::render_link_picker_overlay(model, frame, area);
    }
}

fn render_toc(model: &Model, frame: &mut Frame, area: Rect) {
    if model.browse_mode {
        render_browse_toc(model, frame, area);
    } else {
        render_heading_toc(model, frame, area);
    }
}

fn render_heading_toc(model: &Model, frame: &mut Frame, area: Rect) {
    let headings = model.document.headings();
    let visible_rows = area.height.saturating_sub(2) as usize;
    let max_start = headings.len().saturating_sub(visible_rows);
    let start = model.toc_scroll_offset.min(max_start);
    let end = (start + visible_rows).min(headings.len());

    let items: Vec<Line> = headings
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
        .map(|(i, h)| {
            let indent = "  ".repeat(h.level.saturating_sub(1) as usize);
            let marker = if model.toc_selected == Some(i) {
                ">"
            } else {
                " "
            };
            let base_style = super::style::style_for_line_type(&LineType::Heading(h.level));
            let style = if model.toc_selected == Some(i) {
                base_style.reversed()
            } else {
                base_style
            };
            Line::styled(format!("{}{} {}", marker, indent, h.text), style)
        })
        .collect();

    let toc_block = Block::default()
        .title("Table of Contents")
        .borders(Borders::ALL)
        .border_style(if model.toc_focused {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default()
        });

    let toc = Paragraph::new(items).block(toc_block);
    frame.render_widget(toc, area);
}

fn render_browse_toc(model: &Model, frame: &mut Frame, area: Rect) {
    let entries = &model.browse_entries;
    let visible_rows = area.height.saturating_sub(2) as usize;
    let max_start = entries.len().saturating_sub(visible_rows);
    let start = model.toc_scroll_offset.min(max_start);
    let end = (start + visible_rows).min(entries.len());

    let items: Vec<Line> = entries
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start))
        .map(|(i, entry)| {
            let marker = if model.toc_selected == Some(i) {
                ">"
            } else {
                " "
            };
            let display_name = if entry.is_dir && entry.name != ".." {
                format!("{}/", entry.name)
            } else {
                entry.name.clone()
            };
            let style = if entry.is_dir {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let style = if model.toc_selected == Some(i) {
                style.reversed()
            } else {
                style
            };
            Line::styled(format!("{marker} {display_name}"), style)
        })
        .collect();

    let title = model.browse_dir.file_name().map_or_else(
        || model.browse_dir.display().to_string(),
        |n| n.to_string_lossy().to_string(),
    );

    let toc_block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(if model.toc_focused {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default()
        });

    let toc = Paragraph::new(items).block(toc_block);
    frame.render_widget(toc, area);
}

fn render_document(model: &mut Model, frame: &mut Frame, area: Rect) {
    let search_active = model.search_query.is_some();
    let toast_active = model.active_toast().is_some();
    let hover_active = model.hovered_link_url.is_some();
    let footer_rows =
        1 + u16::from(search_active) + u16::from(toast_active) + u16::from(hover_active);
    // Reserve last line for status bar (+ one search bar line when active).
    let doc_outer_area = Rect {
        height: area.height.saturating_sub(footer_rows),
        ..area
    };
    let search_area = Rect {
        y: area.y + area.height.saturating_sub(1 + u16::from(search_active)),
        height: 1,
        ..area
    };
    let toast_area = Rect {
        y: area.y
            + area
                .height
                .saturating_sub(1 + u16::from(search_active) + u16::from(toast_active)),
        height: 1,
        ..area
    };
    let hover_area = Rect {
        y: area.y
            + area.height.saturating_sub(
                1 + u16::from(search_active) + u16::from(toast_active) + u16::from(hover_active),
            ),
        height: 1,
        ..area
    };
    let status_area = Rect {
        y: area.y + area.height.saturating_sub(1),
        height: 1,
        ..area
    };

    // Render document content with styling
    let visible_lines = model
        .document
        .visible_lines(model.viewport.offset(), model.viewport.height() as usize);
    let mut content = Vec::with_capacity(visible_lines.len());
    for (idx, line) in visible_lines.iter().enumerate() {
        let line_idx = model.viewport.offset() + idx;
        let line_style = super::style::style_for_line_type(line.line_type());
        let mut styled = line.spans().map_or_else(
            || vec![Span::styled(line.content().to_owned(), line_style)],
            |spans| {
                spans
                    .iter()
                    .map(|span| {
                        Span::styled(
                            span.text().to_owned(),
                            super::style::style_for_inline(line_style, span.style()),
                        )
                    })
                    .collect()
            },
        );
        if let Some(query) = model.search_query.as_deref().filter(|q| {
            !q.trim().is_empty() && (q.chars().count() >= 3 || model.search_match_count() > 0)
        }) {
            styled = highlight_spans(&styled, query);
        }
        if let Some(cols) = model.selected_columns(line_idx) {
            styled = super::selection::highlight(styled, cols);
        }
        if *line.line_type() == LineType::Caption {
            styled.insert(0, Span::styled("▏ ", Style::default().fg(Color::Blue)));
        }
        content.push(Line::from(styled));
    }

    let column = super::reading_area(doc_outer_area);
    let doc_block = Block::default()
        .borders(Borders::NONE)
        .padding(Padding::left(DOCUMENT_LEFT_PADDING));
    let doc_area = doc_block.inner(column);
    let doc = Paragraph::new(content).block(doc_block);
    // Clear doc area first so placeholder/image background styles from previous frames do not leak.
    frame.render_widget(Clear, doc_outer_area);
    frame.render_widget(doc, column);

    if model.images_enabled {
        images::render_images(model, frame, doc_area);
    }

    // Render status bar
    if hover_active {
        status::render_hover_link_bar(model, frame, hover_area);
    }
    if toast_active {
        status::render_toast_bar(model, frame, toast_area);
    }
    if search_active {
        status::render_search_bar(model, frame, search_area);
    }
    status::render_status_bar(model, frame, status_area);
}

fn render_editor(model: &Model, frame: &mut Frame, area: Rect) {
    let Some(buf) = &model.editor_buffer else {
        return;
    };

    let toast_active = model.active_toast().is_some();
    let footer_rows = 1 + u16::from(toast_active);
    let editor_area = Rect {
        height: area.height.saturating_sub(footer_rows),
        ..area
    };
    let toast_area = Rect {
        y: area.y + area.height.saturating_sub(1 + u16::from(toast_active)),
        height: 1,
        ..area
    };
    let status_area = Rect {
        y: area.y + area.height.saturating_sub(1),
        height: 1,
        ..area
    };

    // Line number gutter width
    let total_lines = buf.line_count();
    let gutter_width = line_number_width(total_lines);

    let visible_height = editor_area.height as usize;
    let start = model.editor_scroll_offset;
    let end = (start + visible_height).min(total_lines);
    let cursor = buf.cursor();

    let mut content: Vec<Line> = Vec::new();
    for line_idx in start..end {
        let line_text = buf.line_at(line_idx).unwrap_or_default();
        let line_num = format!("{:>width$} ", line_idx + 1, width = gutter_width as usize);

        let mut spans = vec![Span::styled(line_num, Style::default().fg(Color::DarkGray))];

        if line_idx == cursor.line {
            let (before, cursor_grapheme, after) = split_editor_cursor(&line_text, cursor.col);
            let cursor_style = Style::default().bg(Color::White).fg(Color::Black);

            let (before_expanded, mut vcol) = expand_tabs(before, 0);
            if !before_expanded.is_empty() {
                spans.push(Span::raw(before_expanded));
            }

            if cursor_grapheme == "\t" {
                // Tab under cursor: highlight one cell at the tab's start,
                // fill the remainder of the tab stop with plain spaces.
                let n = EDITOR_TAB_WIDTH - (vcol % EDITOR_TAB_WIDTH);
                spans.push(Span::styled(" ".to_string(), cursor_style));
                if n > 1 {
                    spans.push(Span::raw(" ".repeat(n - 1)));
                }
                vcol += n;
            } else {
                let w = cursor_grapheme.width();
                spans.push(Span::styled(cursor_grapheme.to_owned(), cursor_style));
                vcol += w;
            }

            let (after_expanded, _) = expand_tabs(after, vcol);
            if !after_expanded.is_empty() {
                spans.push(Span::raw(after_expanded));
            }
        } else {
            let (expanded, _) = expand_tabs(&line_text, 0);
            spans.push(Span::raw(expanded));
        }

        content.push(Line::from(spans));
    }

    let doc = Paragraph::new(content);
    frame.render_widget(Clear, editor_area);
    frame.render_widget(doc, editor_area);

    // Render toast if active
    if toast_active {
        status::render_toast_bar(model, frame, toast_area);
    }

    // Render editor status bar
    render_editor_status_bar(model, frame, status_area);
}

fn render_editor_status_bar(model: &Model, frame: &mut Frame, area: Rect) {
    let filename = model.file_path.file_name().map_or_else(
        || "untitled".to_string(),
        |s| s.to_string_lossy().to_string(),
    );

    let dirty = model
        .editor_buffer
        .as_ref()
        .is_some_and(crate::editor::EditorBuffer::is_dirty);
    let dirty_indicator = if dirty { " [modified]" } else { "" };

    let cursor_info = model.editor_buffer.as_ref().map_or_else(String::new, |b| {
        let c = b.cursor();
        format!("  Ln {}, Col {}", c.line + 1, c.col + 1)
    });

    let status = format!(" EDIT  {filename}{dirty_indicator}{cursor_info}  Esc:view  Ctrl+S:save");

    let status_bar =
        Paragraph::new(status).style(Style::default().bg(Color::Magenta).fg(Color::White));

    frame.render_widget(status_bar, area);
}

/// Calculate the width needed for line numbers.
pub const fn line_number_width(total_lines: usize) -> u16 {
    if total_lines < 10 {
        1
    } else if total_lines < 100 {
        2
    } else if total_lines < 1_000 {
        3
    } else if total_lines < 10_000 {
        4
    } else if total_lines < 100_000 {
        5
    } else {
        6
    }
}

fn highlight_spans(spans: &[Span<'_>], query: &str) -> Vec<Span<'static>> {
    let needle = query.trim();
    if needle.is_empty() {
        return spans
            .iter()
            .map(|s| Span::styled(s.content.to_string(), s.style))
            .collect();
    }
    // Match the same lowercased line as search, including across inline styles.
    let line: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let lower = line.to_lowercase();
    let needle = needle.to_lowercase();
    let mut matches = lower.match_indices(&needle).peekable();
    let mut offset = 0;
    let mut out = Vec::with_capacity(spans.len());

    for span in spans {
        let text = span.content.as_ref();
        let mut start = 0;
        let mut style = span.style;
        for (idx, grapheme) in text.grapheme_indices(true) {
            while matches
                .peek()
                .is_some_and(|(pos, m)| pos + m.len() <= offset)
            {
                matches.next();
            }
            if matches.peek().is_none() && style == span.style {
                break;
            }
            // Lowercasing can expand İ or shrink K. Only slice at original boundaries.
            offset += grapheme
                .chars()
                .flat_map(char::to_lowercase)
                .map(char::len_utf8)
                .sum::<usize>();
            let next = if matches.peek().is_some_and(|(pos, _)| *pos < offset) {
                span.style.bg(Color::Yellow).fg(Color::Black)
            } else {
                span.style
            };
            if next != style {
                if start < idx {
                    out.push(Span::styled(text[start..idx].to_owned(), style));
                }
                style = next;
                start = idx;
            }
        }
        if start < text.len() {
            out.push(Span::styled(text[start..].to_owned(), style));
        }
    }
    out
}

#[test]
fn search_highlights_across_styles_after_unicode_case_changes() {
    let bold = Style::default().fg(Color::Blue).bold();
    let italic = Style::default().italic();
    let spans = [Span::styled("İ中K", bold), Span::styled("文尾", italic)];
    assert_eq!(
        highlight_spans(&spans, "中k文"),
        vec![
            Span::styled("İ", bold),
            Span::styled("中K", bold.bg(Color::Yellow).fg(Color::Black)),
            Span::styled("文", italic.bg(Color::Yellow).fg(Color::Black)),
            Span::styled("尾", italic),
        ]
    );
}

#[test]
fn search_highlights_whole_graphemes_for_partial_matches() {
    let spans = [Span::raw("aİ中i\u{301}!")];
    let hit = Style::default().bg(Color::Yellow).fg(Color::Black);
    assert_eq!(
        highlight_spans(&spans, "i"),
        vec![
            Span::raw("a"),
            Span::styled("İ", hit),
            Span::raw("中"),
            Span::styled("i\u{301}", hit),
            Span::raw("!"),
        ]
    );
}
