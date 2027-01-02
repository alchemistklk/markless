use markless::app::Model;
use markless::document::{Document, LineType};
use markless::ui;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[test]
fn reader_layout() {
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "reader_layout"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let body = "正文".repeat(30);
    let caption = "图注".repeat(30);
    let source = format!("{body}\n\n![{caption}](plot.png)");
    let heights = HashMap::from([("plot.png".to_owned(), 2)]);
    for (width, content_width, left) in [(44, 40, 2), (214, 96, 59)] {
        assert_eq!(ui::document_content_width(width, false), content_width);
        let doc = Document::parse_with_layout_and_image_heights(&source, content_width, &heights)
            .unwrap();
        assert_eq!(doc.source(), source);
        let mut model = Model::new("article.md".into(), doc, (width, 24));
        let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
        terminal
            .draw(|frame| ui::render(&mut model, frame))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let mut prose = String::new();
        let mut notes = String::new();
        let doc = &model.document;
        for (index, line) in doc.visible_lines(0, doc.line_count()).iter().enumerate() {
            let y = u16::try_from(index).unwrap();
            let text = line.content();
            assert!(!text.contains('▏'));
            let mut x = left;
            match line.line_type() {
                LineType::Caption => {
                    let marker = &buffer[(x, y)];
                    assert_eq!(marker.symbol(), "▏");
                    assert_eq!(marker.fg, Color::Blue);
                    assert_eq!(buffer[(x + 1, y)].symbol(), " ");
                    x += 2;
                    notes.push_str(text);
                }
                LineType::Paragraph => prose.push_str(text),
                _ => continue,
            }
            for col in 0..left {
                assert_eq!(buffer[(col, y)].symbol(), " ");
            }
            for glyph in text.graphemes(true) {
                assert_eq!(buffer[(x, y)].symbol(), glyph);
                x += u16::try_from(glyph.width()).unwrap();
            }
            assert!(x <= left + content_width);
            for col in x..width {
                assert_eq!(buffer[(col, y)].symbol(), " ");
            }
        }
        assert_eq!(prose, body);
        assert_eq!(notes, caption);
    }
}
