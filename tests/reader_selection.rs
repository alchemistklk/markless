use markless::app::{Message, Model, update};
use markless::document::Document;

fn drag(doc: Document, (row, col): (usize, usize), (end, last): (usize, usize)) -> Model {
    let model = Model::new("reader.md".into(), doc, (80, 24));
    let model = update(model, Message::StartSelectionAt(row, col));
    let model = update(model, Message::UpdateSelectionAt(end, last));
    assert!(model.selection_dragging());
    let preview = model.selected_text();
    let model = update(model, Message::EndSelectionAt(end, last));
    assert!(!model.selection_dragging());
    assert_eq!(model.selected_text(), preview);
    model
}

#[test]
fn reader_drag_copy() {
    // Reader mode is cached for the lifetime of the process.
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "reader_drag_copy"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    // Both endpoints touch only one cell of a two-cell grapheme.
    let doc = Document::parse("a界e\u{301}👩‍💻z").unwrap();
    let model = drag(doc, (0, 4), (0, 2));
    assert_eq!(model.selected_text(), Some(("界e\u{301}👩‍💻".into(), 1)));

    let doc = Document::parse_with_layout("```\n  alpha\n  beta\n```", 80).unwrap();
    let first = (0..doc.line_count())
        .find(|&i| doc.line_at(i).unwrap().content().contains("alpha"))
        .unwrap();
    let model = drag(doc, (first + 1, 5), (first, 6));
    assert_eq!(model.selected_text(), Some(("pha\n  be".into(), 2)));

    let heights = std::collections::HashMap::from([("plot.png".to_owned(), 3)]);
    let doc = Document::parse_with_image_heights("![caption](plot.png)", &heights).unwrap();
    let rows = doc.images()[0].line_range.clone();
    assert_eq!(rows.len(), 3);
    let model = drag(doc, (rows.start, 0), (rows.end, 2));
    assert_eq!(model.selected_text(), Some(("cap".into(), 1)));

    // Column drags copy the visible label. Whole-line copy still expands the URL.
    let doc = Document::parse("See [guide](https://example.test).").unwrap();
    let model = drag(doc, (0, 5), (0, 7));
    assert_eq!(model.selected_text(), Some(("uid".into(), 1)));
    let model = update(model, Message::StartSelection(0));
    let model = update(model, Message::EndSelection(0));
    assert_eq!(
        model.selected_text(),
        Some(("See https://example.test.".into(), 1))
    );
}
