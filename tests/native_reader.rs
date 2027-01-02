use markless::document::{DiagramRenderOpts, Document, LineType, RenderedLine};
use unicode_width::UnicodeWidthStr;

fn read(md: &str, width: u16) -> String {
    let opts = DiagramRenderOpts {
        math_as_images: true,
        mermaid_as_images: true,
        no_inline_math: true,
        ..Default::default()
    };
    let doc = Document::parse_with_all_options_and_failures(
        md,
        width,
        &std::collections::HashMap::new(),
        &opts,
    )
    .unwrap();
    assert_eq!(doc.source(), md);
    assert!(doc.images().is_empty());
    assert!(doc.math_sources().is_empty());
    assert!(doc.mermaid_sources().is_empty());
    let lines = doc.visible_lines(0, doc.line_count());
    for line in &lines {
        assert!(!matches!(
            line.line_type(),
            LineType::Image | LineType::CodeBlock
        ));
        assert!(
            line.content().width() <= usize::from(width),
            "{}",
            line.content()
        );
    }
    lines
        .into_iter()
        .map(RenderedLine::content)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn native_article() {
    // Reader mode is process-wide. Keep the normal viewer tests independent.
    if !markless::reader_mode() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env("MARKLESS_READER", "1")
            .args(["--exact", "native_article"])
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }

    let heights = std::collections::HashMap::from([("plot.png".to_owned(), 3)]);
    for md in [
        "![示意图](plot.png)",
        r#"<img src="plot.png" alt="示意图">"#,
    ] {
        let doc = Document::parse_with_image_heights(md, &heights).unwrap();
        let image = &doc.images()[0];
        assert_eq!(image.line_range.len(), 3);
        assert_eq!(doc.links()[0].line, image.line_range.start);
        assert_eq!(
            doc.line_at(image.line_range.end).unwrap().content().trim(),
            "示意图"
        );
    }

    let source = r"前文 $x^2$ 和正文。
$$\frac{a}{b}$$
中间
$$\underbrace{2}_{K,V}\times32\times8\times128\times2=131072$$
下文

~~~mermaid
flowchart TD
 R[新请求] --> A[副本 A 命中]
 R --> B[副本 B 未命中]
 A --> C[排队 56 ms]
 B --> D[排队 9 ms]
~~~

最后一段。";
    for width in [44, 74] {
        let text = read(source, width);
        assert!(text.contains("前文 x² 和正文。"), "{text}");
        assert!(text.contains("中间") && text.contains("下文"));
        assert!(
            text.contains("2  × 32 × 8 × 128 × 2 = 131072\n╰┬╯\nK,V"),
            "{text}"
        );
        assert!(text.contains("排队 56 ms") && text.contains("排队 9 ms") && text.contains('▾'));
        assert!(!text.contains("mermaid") && !text.contains("diagram") && !text.contains("math"));
        assert!(text.trim_end().ends_with("最后一段。"));
    }
    let tree = read(source.split_once("下文").unwrap().1, 24);
    assert!(
        tree.contains("├─ 副本 A 命中") && tree.contains("└─ 排队 9 ms"),
        "{tree}"
    );

    let ring = read(
        r"$$\boxed{T_{Ring}=\underbrace{2(N-1)\alpha}_{启动延迟}+\underbrace{\frac{2(N-1)S}{N\times Bandwidth}}_{数据传输时间}}$$",
        44,
    );
    assert!(
        ring.contains("启动延迟")
            && ring.contains("数据传输时间")
            && ring.contains("N × Bandwidth")
    );
    assert_eq!(ring.lines().filter(|line| line.contains('┬')).count(), 1);
    assert!(ring.trim_end().lines().all(|l| l.width() == 39), "{ring}");

    let aligned = read(
        r"~~~latex
\begin{aligned}s&=\frac{[2,0]}{\sqrt{2}}\\[4pt]w&=\operatorname{softmax}(s)\\&\approx[0.8044,0.1956]\end{aligned}
~~~

$$V=\begin{bmatrix}10&0\\0&5\end{bmatrix}$$",
        44,
    );
    assert!(
        aligned.contains("w = softmax(s)\n  ≈ [0.8044,0.1956]")
            && aligned.contains('⎡')
            && aligned.contains('⎦'),
        "{aligned}"
    );
    let invalid = read("~~~mermaid\nunknown 中文A\n~~~", 8);
    assert_eq!(invalid.replace('\n', ""), "unknown 中文A");
    let tiny = read(r"$$\frac{123456789}{123}$$", 8);
    assert_eq!(tiny.replace('\n', ""), r"\frac{123456789}{123}");
}
