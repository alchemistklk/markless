use markless::app::{Message, Model, update};
use markless::document::Document;
use markless::ui::document_content_width;
use ratatui_image::picker::{Picker, ProtocolType};

fn size(model: &Model, src: &str) -> (u16, u16) {
    let (_, cols, rows) = &model.image_protocols[src];
    (*cols, *rows)
}

#[test]
fn reader_image_budget() {
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "reader_image_budget"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let save = |name: &str, w, h| {
        image::RgbImage::new(w, h)
            .save(dir.path().join(name))
            .unwrap();
    };
    save("tiny.png", 8, 8);
    save("wide.png", 480, 96);
    save("tall.png", 32, 320);
    save("end.png", 64, 48);
    let path = dir.path().join("gallery.md");
    let source = format!(
        "![icon](tiny.png)\n\n![plot](wide.png)\n\n![portrait](tall.png)\n\n{}![end](end.png)",
        "Paragraph.\n\n".repeat(64)
    );
    std::fs::write(&path, source).unwrap();
    #[allow(deprecated)]
    let mut picker = Picker::from_fontsize((8, 16));
    picker.set_protocol_type(ProtocolType::Halfblocks);
    let mut model =
        Model::new(path.clone(), Document::parse("").unwrap(), (96, 31)).with_picker(Some(picker));
    model.load_file(&path).unwrap();

    model.load_nearby_images();
    assert_eq!(model.image_protocols.len(), 2);
    model.load_nearby_images();
    assert_eq!(model.image_protocols.len(), 3);
    assert_eq!(size(&model, "tiny.png"), (1, 1));
    let wide = size(&model, "wide.png");
    let tall = size(&model, "tall.png");
    assert!(wide.0 > tall.0 && wide.1 < tall.1);
    assert!(tall.1 <= model.viewport.height() * 2 / 5);

    model = update(model, Message::Resize(36, 31));
    model.load_nearby_images();
    model.load_nearby_images();
    let narrow = size(&model, "wide.png");
    assert!(narrow.0 < wide.0 && narrow.1 < wide.1);
    assert!(narrow.0 <= document_content_width(36, false) - 4);

    model.viewport.go_to_bottom();
    model.load_nearby_images();
    assert_eq!(model.image_protocols.len(), 1);
    assert_eq!(size(&model, "end.png"), (8, 3));
    let ranges = |model: &Model| {
        model
            .document
            .images()
            .iter()
            .map(|image| image.line_range.clone())
            .collect::<Vec<_>>()
    };
    let measured = ranges(&model);
    assert_eq!(measured[1].len(), usize::from(narrow.1));
    assert_eq!(measured[2].len(), usize::from(tall.1));

    // Changing only the width exposes stale decoded pixels without changing row reservations.
    save("tiny.png", 16, 8);
    model.viewport.go_to_top();
    model.load_nearby_images();
    model.load_nearby_images();
    assert_eq!(model.image_protocols.len(), 3);
    assert_eq!(size(&model, "tiny.png"), (2, 1));
    assert_eq!(size(&model, "wide.png"), narrow);
    assert_eq!(size(&model, "tall.png"), tall);
    assert_eq!(ranges(&model), measured);

    // The Kitty reader measures all local raster figures before the first
    // paint. Jump over a section while the first request is still pending.
    #[allow(deprecated)]
    let mut picker = Picker::from_fontsize((8, 16));
    picker.set_protocol_type(ProtocolType::Kitty);
    let mut model = Model::new(path.clone(), Document::empty(), (96, 31)).with_picker(Some(picker));
    model.load_file(&path).unwrap();
    model.load_nearby_images();
    assert!(model.image_protocols.is_empty());
    let reserved = ranges(&model);
    assert_eq!(reserved[2].len(), 12);
    assert_eq!(reserved[3].len(), 3);
    model.load_nearby_images();
    model.viewport.go_to_bottom();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !model.image_protocols.contains_key("end.png") {
        assert!(std::time::Instant::now() < deadline);
        model.load_nearby_images();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(model.image_protocols.len(), 1);
    assert_eq!(ranges(&model), reserved);
    model = update(model, Message::Resize(96, 16));
    assert_eq!(ranges(&model)[2].len(), 6);
}
