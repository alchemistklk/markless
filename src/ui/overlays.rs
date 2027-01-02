use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Clear, Padding, Paragraph};

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::Model;
use crate::document::LinkRef;

pub fn link_picker_rect(area: Rect, items_len: usize) -> Rect {
    let popup_width = area.width.saturating_sub(16).max(44);
    // Link picker has at most a handful of items
    #[allow(clippy::cast_possible_truncation)]
    let needed_rows = (items_len as u16 * 2) + 4;
    if crate::reader_mode() {
        return centered_popup_rect(
            area.width.saturating_sub(4).clamp(44, 96),
            needed_rows,
            area,
        );
    }
    let popup_height = needed_rows.min(area.height.saturating_sub(4).max(8));
    centered_popup_rect(popup_width, popup_height, area)
}

pub fn link_picker_content_top(popup: Rect) -> u16 {
    if popup.height <= 2 && crate::reader_mode() {
        return popup.y;
    }
    // 1 row for border + 1 row for padding
    popup.y + 2
}

pub fn render_link_picker_overlay(model: &Model, frame: &mut Frame, area: Rect) {
    let items = &model.link_picker_items;
    if items.is_empty() {
        return;
    }
    let popup = link_picker_rect(area, items.len());
    if crate::reader_mode() {
        frame.render_widget(Clear, popup);
        frame.render_widget(reader_picker(items, popup), popup);
        return;
    }

    let mut lines: Vec<Line> = Vec::new();
    for (idx, link) in items.iter().enumerate() {
        let title = if link.text.trim().is_empty() {
            "(untitled link)"
        } else {
            link.text.as_str()
        };
        let left_margin = "   ";
        let number = format!("{}: ", idx + 1);
        lines.push(Line::from(vec![
            Span::raw(left_margin),
            Span::styled(
                number,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                title.to_string(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::raw(left_margin),
            Span::raw("   "),
            Span::styled(link.url.clone(), Style::default().fg(Color::Cyan)),
        ]));
    }
    lines.push(Line::raw(" "));
    lines.push(Line::from(vec![
        Span::raw("   "),
        Span::styled(
            "1-9 open · any key or click outside cancels",
            Style::default().fg(Color::Indexed(245)),
        ),
    ]));

    let block = Block::default()
        .title("Open Link")
        .borders(Borders::ALL)
        .padding(Padding::uniform(1))
        .style(Style::default().bg(Color::Black).fg(Color::White));
    frame.render_widget(Clear, popup);
    frame.render_widget(Paragraph::new(lines).block(block), popup);
}

fn picker_text(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mut used = 0;
    let mut last_fit = 0;
    for cluster in text.trim().graphemes(true) {
        let cluster = if cluster.chars().any(char::is_control) {
            " "
        } else {
            cluster
        };
        used += cluster.width();
        if used > width {
            result.truncate(last_fit);
            result.push('…');
            break;
        }
        result.push_str(cluster);
        if used < width {
            last_fit = result.len();
        }
    }
    result
}

fn reader_picker(items: &[LinkRef], popup: Rect) -> Paragraph<'static> {
    let accent = Style::default().fg(Color::Blue).bold();
    let mut block = Block::default().style(Style::default().bg(Color::Reset).fg(Color::Reset));
    // Mouse selection assigns two rows to every link. Keep the bottom edge
    // clickable only when it actually displays an entry on short screens.
    if popup.height > 2 {
        let mut borders = Borders::TOP;
        if popup.width >= 10 {
            borders |= Borders::LEFT | Borders::RIGHT;
        }
        if usize::from(popup.height) >= items.len() * 2 + 3 {
            borders |= Borders::BOTTOM;
        }
        let pad = u16::from(popup.width >= 20);
        block = block
            .borders(borders)
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::default().fg(Color::DarkGray))
            .padding(Padding::new(pad, pad, 1, 0));
        let header = match popup.width {
            36.. => " Open link · 1–9 open · Esc cancel ",
            22.. => " Links · Esc cancel ",
            9.. => " Links ",
            _ => "",
        };
        block = block.title(Line::styled(header, accent));
    }
    let inner = block.inner(popup);
    let width = usize::from(inner.width);
    let indent = if width >= 4 { "  " } else { "" };
    let mut lines = Vec::new();
    for (idx, link) in items
        .iter()
        .take(usize::from(inner.height).div_ceil(2))
        .enumerate()
    {
        let title = if link.text.trim().is_empty() {
            "(untitled link)"
        } else {
            &link.text
        };
        let key = if indent.is_empty() {
            format!("{}", idx + 1)
        } else {
            format!("{} ", idx + 1)
        };
        let available = width.saturating_sub(key.len());
        lines.push(Line::from(vec![
            Span::styled(key, accent),
            Span::styled(picker_text(title, available), Style::default().bold()),
        ]));
        lines.push(Line::from(vec![
            Span::raw(indent),
            Span::styled(
                picker_text(&link.url, width - indent.len()),
                Style::default().fg(Color::Cyan),
            ),
        ]));
    }
    Paragraph::new(lines).block(block)
}

pub(super) fn help_rect(area: Rect) -> Rect {
    let popup_width = area.width.saturating_sub(12).max(48);
    let popup_height = area.height.saturating_sub(6).max(12);
    centered_popup_rect(popup_width, popup_height, area)
}

pub fn render_help_overlay(model: &Model, frame: &mut Frame, area: Rect) {
    let popup = help_rect(area);

    let global_cfg = model
        .config_global_path
        .as_ref()
        .map_or_else(|| "<unknown>".to_string(), |p| p.display().to_string());
    let local_cfg = model
        .config_local_path
        .as_ref()
        .map_or_else(|| "<none>".to_string(), |p| p.display().to_string());

    let reader = crate::reader_mode();
    let section_style = Style::default()
        .fg(if reader { Color::Blue } else { Color::Yellow })
        .add_modifier(Modifier::BOLD);
    let dim_style = Style::default().fg(if reader {
        Color::DarkGray
    } else {
        Color::Indexed(245)
    });

    let mut all_lines: Vec<Line> = Vec::new();

    // Navigation
    all_lines.push(Line::styled("Navigation", section_style));
    if reader {
        let narrow = popup.width < 28;
        all_lines.push(Line::raw("j/k  Scroll ↓/↑"));
        all_lines.push(Line::raw("g/G  Top/bottom"));
        all_lines.push(Line::raw("Space/b  Page ↓/↑"));
        all_lines.push(Line::raw("Ctrl-d/u  ½ page"));
        all_lines.push(Line::raw("Esc  Back"));
        all_lines.push(Line::raw(""));
        all_lines.push(Line::styled("Reader", section_style));
        all_lines.push(Line::raw("o    Links (1–9)"));
        if model.document.article.is_some() || !model.document.html_sources().is_empty() {
            all_lines.push(Line::raw("v    HTML source"));
        }
        if model.mouse_enabled {
            if narrow {
                all_lines.push(Line::raw("Drag to copy text"));
                all_lines.push(Line::raw("m    Terminal mode"));
            } else {
                all_lines.push(Line::raw("Drag to copy selected text"));
                all_lines.push(Line::raw("m    Terminal selection"));
            }
        } else {
            all_lines.push(Line::raw("m    Mouse mode"));
        }
    } else {
        all_lines.push(Line::raw("  j/k or Up/Down      Scroll"));
        all_lines.push(Line::raw("  Space/PageDown      Page down"));
        all_lines.push(Line::raw("  b/PageUp            Page up"));
        all_lines.push(Line::raw("  Ctrl-d / Ctrl-u     Half page"));
        all_lines.push(Line::raw("  g / G               Top / bottom"));
    }
    all_lines.push(Line::raw(""));

    // Search
    all_lines.push(Line::styled("Search", section_style));
    all_lines.push(Line::raw("  /                   Start search"));
    all_lines.push(Line::raw("  Enter               Next match"));
    all_lines.push(Line::raw("  Esc                 Clear search"));
    all_lines.push(Line::raw(""));

    // TOC
    all_lines.push(Line::styled("TOC", section_style));
    all_lines.push(Line::raw("  t                   Toggle TOC"));
    all_lines.push(Line::raw("  T                   Toggle + focus TOC"));
    all_lines.push(Line::raw("  Tab                 Switch focus"));
    all_lines.push(Line::raw("  j/k, arrows, Enter/Space, mouse, click"));
    all_lines.push(Line::raw("  h / Left            Collapse / parent dir"));
    all_lines.push(Line::raw("  l / Right           Expand / enter dir"));
    all_lines.push(Line::raw(""));

    // Browse
    all_lines.push(Line::styled("Browse", section_style));
    all_lines.push(Line::raw("  B                   Browse directory"));
    all_lines.push(Line::raw("  F                   Focus on file only"));
    all_lines.push(Line::raw("  Backspace           Parent directory (in TOC)"));
    all_lines.push(Line::raw(""));

    // Editor
    all_lines.push(Line::styled("Editor", section_style));
    all_lines.push(Line::raw("  e                   Enter edit mode"));
    all_lines.push(Line::raw("  Ctrl-e              Toggle edit mode"));
    all_lines.push(Line::raw("  Esc                 Return to view mode"));
    all_lines.push(Line::raw("  Ctrl-s              Save file"));
    all_lines.push(Line::raw("  Arrows, Home/End    Navigate"));
    all_lines.push(Line::raw("  Ctrl+Left/Right     Word movement"));
    all_lines.push(Line::raw("  Ctrl+Home/End       Buffer start / end"));
    all_lines.push(Line::raw("  PageUp/PageDown     Scroll editor"));
    all_lines.push(Line::raw(""));

    // Other
    all_lines.push(Line::styled("Other", section_style));
    all_lines.push(Line::raw("  w                   Toggle watch"));
    all_lines.push(Line::raw("  r / R               Reload file"));
    if !reader {
        all_lines.push(Line::raw("  o                   Open visible links (1-9)"));
    }
    all_lines.push(Line::raw("  q / Ctrl-c / Ctrl-q Quit"));
    all_lines.push(Line::raw("  ? / F1              Toggle help"));
    if !reader {
        all_lines.push(Line::raw("  Mouse drag          Select lines + copy"));
    }
    all_lines.push(Line::raw(""));

    // Config
    all_lines.push(Line::styled("Config", section_style));
    all_lines.push(Line::raw(format!("  Global: {global_cfg}")));
    all_lines.push(Line::raw(format!("  Local override: {local_cfg}")));

    let mut block = Block::default()
        .title("Help")
        .borders(Borders::ALL)
        .padding(Padding::uniform(1))
        .style(Style::default().bg(Color::Black).fg(Color::White));

    if reader {
        block = block
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::default().fg(Color::DarkGray))
            .style(Style::default().bg(Color::Reset).fg(Color::Reset));
        if popup.width < 40 || popup.height < 18 {
            block = block.padding(Padding::uniform(0));
        }
    }
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    if inner.is_empty() {
        return;
    }

    // Reserve 1 row at bottom for footer hint
    let content_height_u16 = inner.height.saturating_sub(1);
    let content_height = content_height_u16 as usize;
    let max_scroll = all_lines.len().saturating_sub(content_height);
    let scroll = model.help_scroll_offset.min(max_scroll);

    let end = (scroll + content_height).min(all_lines.len());
    let visible: Vec<Line> = all_lines[scroll..end].to_vec();

    let content_area = Rect::new(inner.x, inner.y, inner.width, content_height_u16);
    frame.render_widget(Paragraph::new(visible), content_area);

    // Footer hint
    let footer_area = Rect::new(inner.x, inner.y + content_height_u16, inner.width, 1);
    let hint = if reader && inner.width < 23 {
        "j/k ↕  Esc close"
    } else {
        "j/k scroll \u{2502} Esc closes"
    };
    let footer = Line::styled(hint, dim_style);
    frame.render_widget(Paragraph::new(footer), footer_area);
}

fn centered_popup_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x + (area.width.saturating_sub(w) / 2);
    let y = area.y + (area.height.saturating_sub(h) / 2);
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod picker_tests {
    use super::*;

    #[test]
    fn picker_truncates_only_between_graphemes() {
        assert_eq!(picker_text("👩‍💻界", 3), "👩‍💻…");
        assert_eq!(picker_text("e\u{301}界", 3), "e\u{301}界");
        assert_eq!(picker_text("界", 1), "…");
        assert_eq!(picker_text("x", 0), "");
        assert_eq!(picker_text("a\nb", 3), "a b");
    }

    #[test]
    fn reader_picker_keeps_two_rows_per_mouse_target() {
        let link = LinkRef {
            text: "Guide".into(),
            url: "docs/".into(),
            line: 0,
        };
        let links = [link.clone(), link];
        for width in 1..=40 {
            for height in 1..=8 {
                let area = Rect::new(1, 1, width, height);
                let mut buffer = Buffer::empty(area);
                reader_picker(&links, area).render(area, &mut buffer);
                let x = area.x
                    + u16::from(height > 2) * (u16::from(width >= 10) + u16::from(width >= 20));
                let top = if height <= 2 {
                    area.y
                } else {
                    link_picker_content_top(area)
                };
                assert_eq!(buffer[(x, top)].symbol(), "1");
                if top + 2 < area.bottom() {
                    assert_eq!(buffer[(x, top + 2)].symbol(), "2");
                }
                if width >= 8 && top + 1 < area.bottom() {
                    assert_eq!(buffer[(x + 2, top)].symbol(), "G");
                    assert_eq!(buffer[(x + 2, top + 1)].symbol(), "d");
                }
            }
        }
    }
}
