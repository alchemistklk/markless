use std::ops::Range;

use ratatui::{style::Color, text::Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) fn highlight(spans: Vec<Span<'static>>, cols: Range<usize>) -> Vec<Span<'static>> {
    if cols.is_empty() {
        return spans;
    }

    // Search and inline styling can put a span boundary inside a grapheme.
    // Render each cluster with the style of its first byte.
    let text: String = spans.iter().map(|span| span.content.as_ref()).collect();
    let mut spans = spans.iter();
    let mut current = spans.next();
    let mut offset = 0;
    let mut col = 0;
    let mut result: Vec<Span<'static>> = Vec::new();
    for (byte, cluster) in text.grapheme_indices(true) {
        while let Some(span) = current {
            if byte < offset + span.content.len() {
                break;
            }
            offset += span.content.len();
            current = spans.next();
        }
        let mut style = current.expect("cluster starts in a source span").style;
        let width = cluster.width();
        if width > 0 && col < cols.end && col + width > cols.start {
            style = style.bg(Color::DarkGray);
        }
        col += width;
        if let Some(last) = result.last_mut()
            && last.style == style
        {
            last.content.to_mut().push_str(cluster);
        } else {
            result.push(Span::styled(cluster.to_owned(), style));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Modifier, Style};

    #[test]
    fn partial_wide_cells_select_whole_clusters_and_keep_inline_styles() {
        let left = Style::default().fg(Color::Blue).bg(Color::Yellow);
        let right = Style::default().add_modifier(Modifier::BOLD);
        let spans = vec![Span::styled("a界", left), Span::styled("👩‍💻b", right)];
        assert_eq!(
            highlight(spans, 2..4),
            vec![
                Span::styled("a", left),
                Span::styled("界", left.bg(Color::DarkGray)),
                Span::styled("👩‍💻", right.bg(Color::DarkGray)),
                Span::styled("b", right),
            ]
        );
    }

    #[test]
    fn style_boundaries_inside_clusters_do_not_change_columns() {
        let spans = vec![
            Span::raw("e"),
            Span::raw("\u{301}👩"),
            Span::raw("\u{200d}💻x"),
        ];
        assert_eq!(
            highlight(spans, 3..4),
            vec![
                Span::raw("e\u{301}👩‍💻"),
                Span::styled("x", Style::default().bg(Color::DarkGray)),
            ]
        );
    }

    #[test]
    fn empty_or_outside_ranges_leave_text_unselected() {
        let spans = vec![Span::raw("界")];
        assert_eq!(highlight(spans.clone(), 1..1), spans);
        assert_eq!(highlight(spans.clone(), 2..usize::MAX), spans);
    }
}
