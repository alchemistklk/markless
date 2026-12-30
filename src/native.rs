//! Text-only display blocks. Layout happens during document reflow, never at paint time.
use crate::document::{InlineSpan, InlineStyle, LineType, RenderedLine};
use mermaid_text::detect::{DiagramKind, detect};
use mermaid_text::types::{EdgeEndpoint, EdgeStyle, Graph};
use rust_latex_parser::{EqNode, parse_equation};
use term_maths::{RenderedBlock as Block, layout::layout};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn article_line(line: &str, math: bool) -> RenderedLine {
    let mut spans = Vec::new();
    let mut start = 0;
    let mut style = InlineStyle::default();
    for (i, ch) in line.char_indices() {
        let next = InlineStyle {
            line_art: matches!(ch, '─'..='╿'),
            math: if math {
                "=×+−<>≈≤≥⇒".contains(ch)
            } else {
                "▾▸◂▴▼▶◀▲".contains(ch)
            },
            ..InlineStyle::default()
        };
        if next != style {
            if i > start {
                spans.push(InlineSpan::new(line[start..i].to_owned(), style));
            }
            style = next;
            start = i;
        }
    }
    spans.push(InlineSpan::new(line[start..].to_owned(), style));
    RenderedLine::with_spans(line.to_owned(), LineType::Paragraph, spans)
}

// A failed layout must not hide the expression, clip the last column or request an image.
fn source_lines(source: &str, width: usize) -> Vec<RenderedLine> {
    let mut result = vec![];
    for line in source.lines() {
        let mut row = String::new();
        let mut used = 0;
        for g in line.graphemes(true) {
            let g = if g == "\t" { "    " } else { g };
            if g.chars().any(char::is_control) {
                continue;
            }
            if !row.is_empty() && used + g.width() > width {
                result.push(RenderedLine::new(
                    std::mem::take(&mut row),
                    LineType::Paragraph,
                ));
                used = 0;
            }
            row.push_str(g);
            used += g.width();
        }
        result.push(RenderedLine::new(row, LineType::Paragraph));
    }
    result
}

fn fits(output: &str, width: usize) -> bool {
    !output.trim().is_empty()
        && output
            .lines()
            .all(|l| !l.chars().any(char::is_control) && l.width() <= width)
}

pub fn diagram(source: &str, width: usize) -> Vec<RenderedLine> {
    let source = source.trim();
    std::panic::catch_unwind(|| draw_diagram(source, width))
        .ok()
        .flatten()
        .map_or_else(
            || source_lines(source, width),
            |text| text.lines().map(|l| article_line(l, false)).collect(),
        )
}

fn draw_diagram(source: &str, width: usize) -> Option<String> {
    if source.len() > 16384 || source.lines().count() > 160 || width < 8 {
        return None;
    }
    let body = source
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .map_or(source, |(_, rest)| rest);
    let graph = match detect(body).ok()? {
        DiagramKind::Flowchart => {
            // Fan-out shorthand can expand quadratically during parsing.
            if body.matches('&').count() > 32 || body.matches("subgraph").count() > 16 {
                return None;
            }
            let graph = mermaid_text::parser::parse(body).ok()?;
            if graph.nodes.is_empty() || graph.nodes.len() > 80 || graph.edges.len() > 120 {
                return None;
            }
            Some(graph)
        }
        DiagramKind::State
        | DiagramKind::Sequence
        | DiagramKind::Class
        | DiagramKind::Er
        | DiagramKind::Pie => None,
        _ => return None,
    };
    for gap in [3, 1] {
        let opts = mermaid_text::RenderOptions {
            max_width: Some(width),
            gaps_override: Some((2, gap)),
            ..Default::default()
        };
        let output = mermaid_text::render_with_options(body, &opts).ok()?;
        // Discard the renderer's outer margin before measuring. The document already has a gutter.
        let indent = output
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start_matches(' ').len())
            .min()?;
        let rows: Vec<_> = output
            .trim_matches('\n')
            .lines()
            .map(|l| l.get(indent..).unwrap_or("").trim_end())
            .collect();
        let text = rows.join("\n");
        if fits(&text, width) {
            return Some(text);
        }
    }
    compact_tree(&graph?, width)
}

// For a narrow column a plain rooted flow can use indentation. Never
// flatten joins, cycles or non-directional edges into a misleading tree.
fn compact_tree(graph: &Graph, width: usize) -> Option<String> {
    if !graph.subgraphs.is_empty()
        || graph.edges.len() + 1 != graph.nodes.len()
        || graph.edges.iter().any(|e| {
            e.start != EdgeEndpoint::None
                || e.end != EdgeEndpoint::Arrow
                || e.style != EdgeStyle::Solid
        })
        || graph.nodes.iter().any(|n| n.label.contains('\n'))
    {
        return None;
    }
    let root = graph
        .nodes
        .iter()
        .find(|n| !graph.edges.iter().any(|e| e.to == n.id))?;
    let mut rows = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![(root, String::new(), String::new())];
    while let Some((node, prefix, branch)) = stack.pop() {
        if !seen.insert(&node.id) {
            return None;
        }
        rows.push(format!("{branch}{}", node.label));
        let children: Vec<_> = graph.edges.iter().filter(|e| e.from == node.id).collect();
        for (i, e) in children.iter().enumerate().rev() {
            let last = i + 1 == children.len();
            let limb = if last { "└─ " } else { "├─ " };
            let indent = if last { "   " } else { "│  " };
            let label = e
                .label
                .as_ref()
                .map_or_else(String::new, |s| format!("{s} → "));
            stack.push((
                graph.node(&e.to)?,
                format!("{prefix}{indent}"),
                format!("{prefix}{limb}{label}"),
            ));
        }
    }
    let output = rows.join("\n");
    (rows.len() == graph.nodes.len() && fits(&output, width)).then_some(output)
}

pub fn equation(source: &str, width: usize) -> Vec<RenderedLine> {
    let source = source.trim();
    std::panic::catch_unwind(|| draw_equation(source, width))
        .ok()
        .flatten()
        .filter(|s| !s.contains('\\') && fits(s, width))
        .map_or_else(
            || source_lines(source, width),
            |text| {
                text.lines()
                    .map(|l| article_line(l.trim_end(), true))
                    .collect()
            },
        )
}

fn draw_equation(source: &str, width: usize) -> Option<String> {
    // Bound work before entering the recursive parser and allocating a two-dimensional grid.
    if source.len() > 2048 || source.matches(['{', '\\', '^', '_']).count() > 128 {
        return None;
    }
    let inner = source
        .strip_prefix(r"\boxed{")
        .and_then(crate::math::extract_braced_content)
        .and_then(|(s, rest)| rest.is_empty().then_some(s));
    let body = inner.unwrap_or(source).trim();
    let output = if let Some(rows) = body
        .strip_prefix(r"\begin{aligned}")
        .and_then(|s| s.strip_suffix(r"\end{aligned}"))
    {
        aligned(rows)?
    } else {
        expression(body).to_string()
    };
    let cols = output.lines().map(UnicodeWidthStr::width).max()?;
    if inner.is_none() || cols + 4 > width {
        return Some(output);
    }
    let rule = "─".repeat(cols + 2);
    let mut lines = vec![format!("╭{rule}╮")];
    lines.extend(
        output
            .lines()
            .map(|l| format!("│ {l}{} │", " ".repeat(cols - l.width()))),
    );
    lines.push(format!("╰{rule}╯"));
    Some(lines.join("\n"))
}

// Each side of & has its own baseline. Align the operators, even on continuation rows.
fn aligned(source: &str) -> Option<String> {
    if source.contains(r"\begin{") {
        return None;
    }
    let mut parts = vec![];
    for (i, row) in source.split(r"\\").enumerate() {
        let mut row = row.trim();
        if i != 0
            && let Some(rest) = row.strip_prefix('[')
        {
            let (spacing, next) = rest.split_once(']')?;
            if spacing.strip_suffix("pt")?.parse::<f32>().is_err() {
                return None;
            }
            row = next.trim();
        }
        if row.is_empty() {
            continue;
        }
        let (left, right) = row.split_once('&').unwrap_or(("", row));
        if right.contains('&') {
            return None;
        }
        parts.push((expression(left), expression(right)));
    }
    let indent = parts.iter().map(|(l, _)| l.width()).max()?;
    Some(
        parts
            .into_iter()
            .map(|(l, r)| {
                let spaces = Block::from_text(&" ".repeat(indent - l.width()));
                spaces.beside(&l).beside(&r).to_string()
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn expression(input: &str) -> Block {
    let node = parse_equation(input.trim());
    let nodes = match &node {
        EqNode::Seq(nodes) => nodes.as_slice(),
        _ => std::slice::from_ref(&node),
    };
    if !nodes.iter().any(|n| matches!(n, EqNode::Brace { .. })) {
        return layout(&node);
    }
    // Put sibling annotations below the deepest denominator on the same row.
    let depth = nodes
        .iter()
        .filter_map(|n| match n {
            EqNode::Brace {
                content,
                over: false,
                ..
            } => {
                let block = layout(content);
                Some(block.height().saturating_sub(block.baseline() + 1))
            }
            _ => None,
        })
        .max()
        .unwrap_or(0);
    nodes.iter().fold(Block::empty(), |acc, n| {
        let block = match n {
            EqNode::Brace {
                content,
                label,
                over,
            } => {
                let body = layout(content);
                let caption = label.as_deref().map_or_else(Block::empty, layout);
                let w = body.width().max(caption.width()).max(3);
                let (left, center, right) = if *over {
                    ('╭', '┴', '╮')
                } else {
                    ('╰', '┬', '╯')
                };
                let rule = Block::from_text(&format!(
                    "{left}{}{center}{}{right}",
                    "─".repeat((w - 3) / 2),
                    "─".repeat((w - 2) / 2)
                ));
                let caption = if caption.is_empty() {
                    caption
                } else {
                    caption.center_in(w)
                };
                let body = body.center_in(w);
                if *over {
                    let top = Block::above(&caption, &rule, 0);
                    Block::above(&top, &body, top.height() + body.baseline())
                } else {
                    let below = body.height().saturating_sub(body.baseline() + 1);
                    let bottom = Block::above(&rule, &caption, 0);
                    Block::above(
                        &body.pad(0, 0, 0, depth.saturating_sub(below)),
                        &bottom,
                        body.baseline(),
                    )
                }
            }
            _ => layout(n),
        };
        acc.beside(&block)
    })
}
