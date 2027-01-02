use markless::app::{Message, Model, update};
use markless::document::Document;
use markless::{search, ui};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

fn draw(model: &mut Model) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|frame| ui::render(model, frame)).unwrap();
    terminal.backend().buffer().clone()
}

#[test]
fn reader_search() {
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "reader_search"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let heights = std::collections::HashMap::from([("plot.png".to_owned(), 2)]);
    let doc = Document::parse_with_image_heights("![图A界尾](plot.png)", &heights).unwrap();
    let row = doc.images()[0].line_range.end;
    let y = u16::try_from(row).unwrap();
    assert_eq!(doc.line_at(row).unwrap().content(), "图A界尾");
    assert!(search::find_matches(&doc, "▏").is_empty());

    let model = Model::new("reader.md".into(), doc, (80, 24));
    let mut model = update(model, Message::StartSearchWith("a界".into()));
    assert_eq!(model.search_match_count(), 0);
    assert_ne!(draw(&mut model)[(6, y)].bg, Color::Yellow);

    // Enter commits the short query. The marker occupies two extra display cells.
    model = update(model, Message::NextMatch);
    assert_eq!(model.search_match_count(), 1);
    let buffer = draw(&mut model);
    assert_eq!(buffer[(2, y)].symbol(), "▏");
    assert_eq!(buffer[(6, y)].symbol(), "A");
    assert_eq!(buffer[(7, y)].symbol(), "界");
    assert_eq!(buffer[(6, y)].bg, Color::Yellow);
    assert_eq!(buffer[(7, y)].bg, Color::Yellow);
    assert_ne!(buffer[(9, y)].bg, Color::Yellow);

    model = update(model, Message::StartSelectionAt(row, 0));
    model = update(model, Message::EndSelectionAt(row, 2));
    assert_eq!(model.selected_text(), Some(("图A".into(), 1)));
    let buffer = draw(&mut model);
    assert_ne!(buffer[(2, y)].bg, Color::DarkGray);
    assert_eq!(buffer[(4, y)].bg, Color::DarkGray);
    assert_eq!(buffer[(6, y)].bg, Color::DarkGray);
    assert_eq!(buffer[(7, y)].bg, Color::Yellow);

    let doc = Document::parse("前**中K**文尾").unwrap();
    let model = Model::new("reader.md".into(), doc, (80, 24));
    let mut model = update(model, Message::StartSearchWith("中k文".into()));
    assert_eq!(model.search_match_count(), 1);
    let buffer = draw(&mut model);
    assert!(buffer[(6, 0)].modifier.contains(Modifier::BOLD));
    assert!(!buffer[(7, 0)].modifier.contains(Modifier::BOLD));
    model = update(model, Message::ClearSearch);
    let cleared = draw(&mut model);
    for x in [4, 6, 7] {
        assert_eq!(buffer[(x, 0)].bg, Color::Yellow);
        assert_ne!(cleared[(x, 0)].bg, Color::Yellow);
    }
}
