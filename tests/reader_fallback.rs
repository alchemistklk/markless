use markless::app::{Message, Model, update};
use markless::{document::prepare_document_from_bytes, ui};
use ratatui::{Terminal, backend::TestBackend};

#[test]
fn reader_image_fallback() {
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "reader_image_fallback"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let html = r#"<article>
        <img alt="趋势图" src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=">
        <img alt="路线图" src="data:image/unknown;base64,QUJDRA==">
        <p><a href="details.md">查看详情</a></p>
    </article>"#;
    let path = std::path::Path::new("report.html");
    let doc = prepare_document_from_bytes(path, html.as_bytes().to_vec(), 76);
    assert_eq!(doc.images().len(), 1);
    let mut model = Model::new(path.into(), doc, (80, 24));
    model.images_enabled = false;
    let mut model = update(model, Message::Resize(44, 24));
    let mut terminal = Terminal::new(TestBackend::new(44, 24)).unwrap();
    terminal
        .draw(|frame| ui::render(&mut model, frame))
        .unwrap();

    let screen: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol().trim())
        .collect();
    for text in ["趋势图", "路线图", "查看详情"] {
        assert!(screen.contains(text), "{screen}");
    }
    assert_eq!(screen.matches("[图片]").count(), 1, "{screen}");
    assert_eq!(screen.matches("趋势图").count(), 1, "{screen}");
    for hidden in ["加载图片", "article://", "base64", "iVBOR", "QUJDRA"] {
        assert!(!screen.contains(hidden), "{screen}");
    }
    assert_eq!(model.document.links().len(), 1);
    assert_eq!(model.document.links()[0].url, "details.md");

    let long = format!("<article>{}</article>", "<p>图文阅读</p>".repeat(80));
    let doc = prepare_document_from_bytes(path, long.into_bytes(), 76);
    let mut model = Model::new(path.into(), doc, (80, 24));
    model.viewport.go_to_line(73);
    model = update(model, Message::ToggleHtml);
    assert_eq!(model.viewport.offset(), 0);
    model = update(model, Message::ToggleHtml);
    assert_eq!(model.viewport.offset(), 73);
}
