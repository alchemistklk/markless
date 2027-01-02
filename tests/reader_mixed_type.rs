use markless::document::{Document, LineType, prepare_document_from_bytes};
use std::collections::HashMap;
use unicode_width::UnicodeWidthStr;

#[test]
fn mixed_article() {
    if !markless::reader_mode() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "mixed_article"])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    image::RgbaImage::new(8, 4)
        .save(dir.path().join("plot.png"))
        .unwrap();
    let path = dir.path().join("report.html");
    let heights = HashMap::from([("plot.png".to_owned(), 2)]);
    let mixed = Document::parse_with_image_heights(
        "[前文](before.md) **示例** [![对照图](plot.png)](detail.md) [后文](after.md)",
        &heights,
    )
    .unwrap();
    let image = &mixed.images()[0];
    assert!(mixed.line_at(0).unwrap().content().contains("前文 示例"));
    assert_eq!(
        mixed.line_at(image.line_range.end).unwrap().content(),
        "对照图"
    );
    assert_eq!(
        mixed
            .links()
            .iter()
            .map(|link| link.url.as_str())
            .collect::<Vec<_>>(),
        ["before.md", "detail.md", "after.md"]
    );
    let last = mixed.links().last().unwrap();
    assert!(
        last.line > image.line_range.end
            && mixed.line_at(last.line).unwrap().content().contains("后文")
    );

    let md = "**本次测试**记录了延迟，参见《性能报告》。\n\n\
              |区域|平均延迟|\n|---|---:|\n|华东|0.01234000|\n|华北|12.34567890|\n\n\
              ![各区域延迟变化趋势（毫秒）](plot.png)";
    let html = r#"<article><p><strong>本次测试</strong>记录了延迟，参见《性能报告》。</p>
        <table><tr><th>区域</th><th>平均延迟</th></tr>
        <tr><td>华东</td><td>0.01234000</td></tr>
        <tr><td>华北</td><td>12.34567890</td></tr></table>
        <figure><img src="plot.png"><figcaption>各区域延迟变化趋势（毫秒）</figcaption></figure>
        </article>"#;

    for width in [18, 20, 26, 64] {
        for doc in [
            Document::parse_with_layout_and_image_heights(md, width, &heights).unwrap(),
            prepare_document_from_bytes(&path, html.as_bytes().to_vec(), width),
        ] {
            let lines = doc.visible_lines(0, doc.line_count());
            let mut prose = String::new();
            let mut caption = String::new();
            let mut table = String::new();
            for line in &lines {
                let text = line.content();
                let gutter = if *line.line_type() == LineType::Caption {
                    2
                } else {
                    0
                };
                match line.line_type() {
                    LineType::Paragraph => prose.push_str(text),
                    LineType::Caption => caption.push_str(text),
                    LineType::Table => {
                        table.push_str(text);
                        table.push('\n');
                    }
                    _ => continue,
                }
                assert!(
                    text.width() + gutter <= usize::from(width),
                    "{width}: {text}"
                );
                assert!(
                    !text.trim_start().starts_with(['，', '。', '》', '）']),
                    "{text}"
                );
                assert!(!text.trim_end().ends_with(['《', '（']), "{text}");
            }
            assert_eq!(prose, "本次测试记录了延迟，参见《性能报告》。");
            assert!(lines.iter().any(|line| line.spans().is_some_and(|spans| {
                spans
                    .iter()
                    .any(|s| s.style().strong && s.text() == "本次测试")
            })));
            for value in [
                "区域",
                "平均延迟",
                "华东",
                "华北",
                "0.01234000",
                "12.34567890",
            ] {
                assert!(table.contains(value), "{value} missing from {table}");
            }
            assert_eq!(caption, "各区域延迟变化趋势（毫秒）");
            assert_eq!(
                lines[doc.images()[0].line_range.end].line_type(),
                &LineType::Caption
            );
        }
    }
}
