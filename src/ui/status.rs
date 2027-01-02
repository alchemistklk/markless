use ratatui::prelude::*;
use ratatui::widgets::Paragraph;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::app::Model;

pub fn render_hover_link_bar(model: &Model, frame: &mut Frame, area: Rect) {
    let Some(url) = model.hovered_link_url.as_deref() else {
        return;
    };
    if crate::reader_mode() {
        let width = usize::from(area.width);
        let label = match width {
            20.. => "  link  ",
            10.. => "link  ",
            _ => "",
        };
        let address = fit_bar_text(url, width - label.len(), false);
        let line = Line::from(vec![
            Span::styled(label, Style::default().fg(Color::DarkGray)),
            Span::styled(address, Style::default().fg(Color::Blue)),
        ]);
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    let bar = Paragraph::new(format!("link: {url}"))
        .style(Style::default().bg(Color::Blue).fg(Color::White));
    frame.render_widget(bar, area);
}

pub fn render_search_bar(model: &Model, frame: &mut Frame, area: Rect) {
    let query = model.search_query.as_deref().unwrap_or_default();
    let large_file = model.document.line_count() > 10_000;
    let deferred = large_file && model.search_match_count() == 0 && !query.trim().is_empty();
    let match_info = if query.trim().is_empty() {
        String::new()
    } else if deferred {
        "  [Enter to search]".to_string()
    } else if let Some((current, total)) = model.current_search_match() {
        format!("  [{current}/{total}]")
    } else {
        String::new()
    };
    if crate::reader_mode() {
        let line = reader_search(query, &match_info, deferred, usize::from(area.width));
        frame.render_widget(Paragraph::new(line), area);
        return;
    }
    let text = format!("/{query}{match_info}  Enter: next  Esc: clear");
    let bar = Paragraph::new(text).style(Style::default().bg(Color::Blue).fg(Color::White));
    frame.render_widget(bar, area);
}

fn reader_search(query: &str, matches: &str, deferred: bool, width: usize) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    let prompt = if width >= 20 { "  /" } else { "/" };
    let available = width - prompt.len();
    let mut room = available.saturating_sub(query.width().clamp(4, 12));
    let info = if matches.len() <= room { matches } else { "" };
    room -= info.len();
    let hint = if deferred {
        "  Esc: clear"
    } else {
        "  Enter: next  Esc: clear"
    };
    let hint = if hint.len() <= room { hint } else { "" };
    let tail = fit_bar_text(query, available - info.len() - hint.len(), true);
    Line::from(vec![
        Span::styled(prompt, Style::default().fg(Color::Blue)),
        Span::raw(tail),
        Span::styled(
            format!("{info}{hint}"),
            Style::default().fg(Color::DarkGray),
        ),
    ])
}

// Keep the URL origin visible, or the end of the query where typing continues.
fn fit_bar_text(text: &str, width: usize, keep_end: bool) -> String {
    if width == 0 {
        return String::new();
    }
    let text = text.replace(char::is_control, " ");
    if text.width() <= width {
        return text;
    }
    let mut clusters = text.graphemes(true);
    let mut left = width - 1;
    let mut bytes = 0;
    while let Some(cluster) = if keep_end {
        clusters.next_back()
    } else {
        clusters.next()
    } {
        if cluster.width() > left {
            break;
        }
        left -= cluster.width();
        bytes += cluster.len();
    }
    if keep_end {
        format!("…{}", &text[text.len() - bytes..])
    } else {
        format!("{}…", &text[..bytes])
    }
}

pub fn render_status_bar(model: &Model, frame: &mut Frame, area: Rect) {
    let filename = model.file_path.file_name().map_or_else(
        || "untitled".to_string(),
        |s| s.to_string_lossy().to_string(),
    );

    if crate::reader_mode() {
        let footer = reader_footer(model, &filename, usize::from(area.width));
        frame.render_widget(Paragraph::new(footer), area);
        return;
    }

    let percent = model.viewport.scroll_percent();
    let line_info = format!(
        "Line {}/{}",
        model.viewport.offset() + 1,
        model.viewport.total_lines()
    );

    let watch_indicator = if model.watch_enabled {
        " [watching]"
    } else {
        ""
    };
    let toc_indicator = if model.toc_visible { " [TOC]" } else { "" };

    let status =
        format!(" {filename}  [{percent}%]  {line_info}{watch_indicator}{toc_indicator}  ?:help");

    let status_bar =
        Paragraph::new(status).style(Style::default().bg(Color::DarkGray).fg(Color::White));

    frame.render_widget(status_bar, area);
}

pub fn render_toast_bar(model: &Model, frame: &mut Frame, area: Rect) {
    let Some((message, level)) = model.active_toast() else {
        return;
    };
    let (prefix, style) = match level {
        crate::app::ToastLevel::Info => (
            "[info]",
            Style::default().bg(Color::DarkGray).fg(Color::White),
        ),
        crate::app::ToastLevel::Warning => (
            "[warn]",
            Style::default().bg(Color::Yellow).fg(Color::Black),
        ),
        crate::app::ToastLevel::Error => {
            ("[error]", Style::default().bg(Color::Red).fg(Color::White))
        }
    };
    let toast = Paragraph::new(format!("{prefix} {message}")).style(style);
    frame.render_widget(toast, area);
}

fn reader_footer(model: &Model, filename: &str, width: usize) -> Line<'static> {
    let filename = filename.replace(char::is_control, " ");
    let total = model.viewport.total_lines();
    let current = (model.viewport.offset() + 1).min(total);
    let percent = format!("{}%", model.viewport.scroll_percent());
    let watch = if model.watch_enabled { "watch  " } else { "" };
    let toc = if model.toc_visible { "TOC  " } else { "" };
    let margin = if width >= 20 { "  " } else { "" };
    let inner = width - 2 * margin.len();
    // Keep enough of the title to identify the file before adding details.
    let reserved = filename.width().min(12);
    let details = [
        format!("{watch}{toc}{current}/{total}  {percent}  ?:help"),
        format!("{watch}{toc}{percent}  ?:help"),
        format!("{watch}{toc}{percent}"),
        percent,
    ]
    .into_iter()
    .find(|text| reserved + 2 + text.len() <= inner)
    .unwrap_or_default();
    let available = inner - details.len();
    let title = fit_filename(
        &filename,
        available.saturating_sub(if details.is_empty() { 0 } else { 2 }),
    );
    let gap = " ".repeat(available.saturating_sub(title.width()));
    Line::from(vec![
        Span::raw(margin),
        Span::styled(title, Style::default().fg(Color::Blue)),
        Span::raw(gap),
        Span::styled(details, Style::default().fg(Color::DarkGray)),
        Span::raw(margin),
    ])
}

fn fit_filename(name: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if name.width() <= width {
        return name.to_owned();
    }
    let mut remaining = width - 1; // ellipsis
    let mut suffix = "";
    if let Some((stem, extension)) = name.rsplit_once('.')
        && !extension.is_empty()
        && let Some(first) = stem.graphemes(true).next()
        && first.width() + name[stem.len()..].width() <= remaining
    {
        suffix = &name[stem.len()..];
        remaining -= suffix.width();
    }
    let mut title = String::new();
    for cluster in name.graphemes(true) {
        if cluster.width() > remaining {
            break;
        }
        remaining -= cluster.width();
        title.push_str(cluster);
    }
    title.push('…');
    title.push_str(suffix);
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn reader_bars_keep_url_start_and_latest_search_graphemes() {
        assert_eq!(fit_bar_text("a👩‍💻/日志", 4, false), "a👩‍💻…");
        assert_eq!(fit_bar_text("a\nb", 3, false), "a b");
        assert_eq!(
            reader_search("日志👩‍💻", "  [1/2]", false, 4).to_string(),
            "/…👩‍💻"
        );
        for width in 0..=60 {
            assert!(reader_search("日志👩‍💻", "  [1/2]", false, width).width() <= width);
        }
    }

    #[test]
    fn narrow_titles_keep_whole_graphemes_and_extension_when_possible() {
        assert_eq!(fit_filename("👩‍💻日志.md", 6), "👩‍💻….md");
        assert_eq!(fit_filename("e\u{301}tude.md", 5), "e\u{301}….md");
        assert_eq!(fit_filename("阅读笔记.md", 3), "阅…");
        assert_eq!(fit_filename("阅读笔记.md", 0), "");
    }

    #[test]
    fn reader_footer_fits_without_partial_hints() {
        let mut model = Model::new("test.md".into(), Document::parse("test").unwrap(), (80, 24));
        model.watch_enabled = true;
        model.toc_visible = true;
        for width in 0..=80 {
            let line = reader_footer(&model, "阅读 👩‍💻 notes.md", width);
            assert_eq!(line.width(), width);
            assert_eq!(line.spans[1].style.fg, Some(Color::Blue));
            if width == 80 {
                let text = line.to_string();
                assert!(text.contains("watch  TOC"));
                assert!(text.ends_with("%  ?:help  "));
            }
        }
    }
}
