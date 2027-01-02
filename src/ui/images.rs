use ratatui::prelude::*;
use ratatui_image::protocol::StatefulProtocolType;
use ratatui_image::{CropOptions, Resize, StatefulImage};

use crate::app::Model;

/// Compute the horizontal offset for centering an image within the effective
/// content width. When `wrap_width` is set and smaller than `doc_area_width`,
/// the image is centered within the wrap width instead of the full area.
pub fn image_x_offset(doc_area_width: u16, image_cols: u16, wrap_width: Option<u16>) -> u16 {
    let effective_width = match wrap_width {
        Some(w) if w > 0 => doc_area_width.min(w),
        _ => doc_area_width,
    };
    effective_width.saturating_sub(image_cols) / 2
}

pub fn render_images(model: &mut Model, frame: &mut Frame, doc_area: Rect) {
    // Render images to temp buffer, copy visible portion to frame
    // Terminal scroll offsets fit in i32
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let vp_top = model.viewport.offset() as i32;
    let vp_bottom = vp_top + i32::from(doc_area.height);
    let image_scroll_settling = model.is_image_scroll_settling();
    crate::perf::log_event(
        "render.document",
        format!(
            "vp={}..{} doc_area={}x{} images_cached={}",
            vp_top,
            vp_bottom,
            doc_area.width,
            doc_area.height,
            model.image_protocols.len()
        ),
    );

    if model.image_protocols.is_empty() {
        return;
    }

    let overlay = if model.help_visible {
        Some(super::overlays::help_rect(frame.area()))
    } else if model.link_picker_active() {
        Some(super::overlays::link_picker_rect(
            frame.area(),
            model.link_picker_items.len(),
        ))
    } else {
        None
    };
    for img_ref in model.document.images() {
        let Some((protocol, img_width, img_height)) = model.image_protocols.get_mut(&img_ref.src)
        else {
            continue;
        };
        let source = if img_ref.src.starts_with("data:") {
            "embedded"
        } else {
            &img_ref.src
        };
        // Inline image references can share a line with prose. Only paint
        // reserved image rows, even while cached dimensions lag behind reflow.
        if !model
            .document
            .line_at(img_ref.line_range.start)
            .is_some_and(|line| matches!(line.line_type(), crate::document::LineType::Image))
        {
            continue;
        }
        let rows = u16::try_from(img_ref.line_range.len()).unwrap_or(u16::MAX);
        let img_height = (*img_height).min(rows);
        if img_height == 0 || *img_width == 0 || doc_area.width == 0 {
            continue;
        }
        // Height-limited Kitty images can write fewer columns than their slot.
        let kitty = matches!(protocol.protocol_type(), StatefulProtocolType::Kitty(_));
        let (img_width, img_height) = if kitty {
            let bounds = Rect::new(0, 0, (*img_width).min(doc_area.width), img_height);
            let fitted = protocol.size_for(Resize::Scale(None), bounds);
            (fitted.width, fitted.height)
        } else {
            (*img_width, img_height)
        };

        // Terminal line indices fit in i32
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let img_top = img_ref.line_range.start as i32;
        let img_bottom = img_top + i32::from(img_height);

        // Skip if no overlap with viewport
        if img_bottom <= vp_top || img_top >= vp_bottom {
            continue;
        }
        crate::perf::log_event(
            "render.image.visible",
            format!("src={source} img={img_top}..{img_bottom} img_size={img_width}x{img_height}"),
        );

        // Calculate which rows of temp buffer are visible
        let rel_y = img_top - vp_top;
        // Values are clamped non-negative and bounded by terminal dimensions
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let src_start = (-rel_y).max(0) as u16;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let dst_y = doc_area.y + rel_y.max(0) as u16;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let visible_rows = (img_bottom.min(vp_bottom) - img_top.max(vp_top)) as u16;
        let visible_cols = img_width.min(doc_area.width);
        if visible_rows == 0 || visible_cols == 0 {
            continue;
        }

        // Center images that are narrower than the document area and
        // clear the full row width so placeholder text doesn't peek out.
        let x_offset = image_x_offset(doc_area.width, visible_cols, model.wrap_width);
        // A Kitty anchor writes a whole row. Omit only rows crossed by
        // the popup, leaving the rest of the picture and other images intact.
        let visible = Rect::new(doc_area.x + x_offset, dst_y, visible_cols, visible_rows);
        let blocked = overlay
            .filter(|popup| kitty && popup.intersects(visible))
            .map_or(0..0, |popup| popup.top()..popup.bottom());
        let first_row = if blocked.contains(&dst_y) {
            blocked.end - dst_y
        } else {
            0
        };
        if visible_cols < doc_area.width || !blocked.is_empty() {
            let frame_buf = frame.buffer_mut();
            for row in 0..visible_rows {
                let dst_row = dst_y + row;
                if dst_row < frame_buf.area.height {
                    for col in 0..doc_area.width {
                        frame_buf[(doc_area.x + col, dst_row)]
                            .set_symbol(" ")
                            .set_diff_option(ratatui::buffer::CellDiffOption::None);
                    }
                }
            }
        }

        if first_row >= visible_rows {
            // Keep the upload pending until at least one anchor can be sent.
            continue;
        }

        if matches!(protocol.protocol_type(), StatefulProtocolType::ITerm2(_)) {
            if image_scroll_settling {
                // iTerm2/Warp can flicker when re-embedding inline images during rapid scroll.
                // Draw a cheap gray placeholder while scrolling; restore image on settle.
                let frame_buf = frame.buffer_mut();
                for row in 0..visible_rows {
                    let dst_row = dst_y + row;
                    if dst_row >= frame_buf.area.height {
                        continue;
                    }
                    for col in 0..visible_cols {
                        let dst_cell = &mut frame_buf[(doc_area.x + x_offset + col, dst_row)];
                        dst_cell
                            .set_symbol(" ")
                            .set_bg(Color::DarkGray)
                            .set_fg(Color::DarkGray)
                            .set_diff_option(ratatui::buffer::CellDiffOption::None);
                    }
                }
                crate::perf::log_event(
                    "render.image.placeholder",
                    format!(
                        "src={source} y={dst_y} rows={visible_rows} cols={visible_cols} reason=active-scroll"
                    ),
                );
                continue;
            }

            // iTerm2 inline graphics store the payload in a single anchor cell; row-slicing the
            // rendered buffer breaks scrolling and causes stale/overwritten content.
            let crop = if src_start > 0 {
                Resize::Crop(Some(CropOptions {
                    clip_top: true,
                    clip_left: false,
                }))
            } else {
                Resize::Crop(None)
            };
            let image_widget = StatefulImage::default().resize(crop);
            image_widget.render(
                Rect::new(doc_area.x + x_offset, dst_y, visible_cols, visible_rows),
                frame.buffer_mut(),
                protocol,
            );
            crate::perf::log_event(
                "render.image.direct",
                format!(
                    "src={source} y={dst_y} rows={visible_rows} cols={visible_cols} src_start={src_start} mode=iterm2-crop"
                ),
            );
            continue;
        }

        // Non-iTerm2 protocols are safe to render to a temp buffer and then blit row slices.
        let temp_area = Rect::new(0, 0, img_width, img_height);
        let mut temp_buf = ratatui::buffer::Buffer::empty(temp_area);
        let resize = if matches!(
            protocol.protocol_type(),
            StatefulProtocolType::Halfblocks(_)
        ) {
            // Nearest-neighbor causes strong color aliasing artifacts in half-cell mode.
            Resize::Scale(Some(image::imageops::FilterType::CatmullRom))
        } else {
            Resize::Scale(None)
        };
        let image_widget = StatefulImage::default().resize(resize);
        image_widget.render(temp_area, &mut temp_buf, protocol);

        // Kitty attaches the one-time upload to row zero. A jump can make
        // a later row the first one ever copied to the terminal.
        let first_src = src_start + first_row;
        if first_src > 0
            && kitty
            && let Some((upload, _)) = temp_buf[(0, 0)].symbol().split_once("\x1b[s")
            && !upload.is_empty()
        {
            let symbol = format!("{upload}{}", temp_buf[(0, first_src)].symbol());
            temp_buf[(0, first_src)].set_symbol(&symbol);
        }

        // Terminal.app and other non-truecolor terminals behave better with indexed colors
        // than repeated truecolor updates in halfblock mode.
        if matches!(
            protocol.protocol_type(),
            StatefulProtocolType::Halfblocks(_)
        ) && !crate::image::supports_truecolor_terminal()
        {
            for row in 0..temp_area.height {
                for col in 0..temp_area.width {
                    let cell = &mut temp_buf[(col, row)];
                    if let Color::Rgb(r, g, b) = cell.fg {
                        cell.fg = Color::Indexed(rgb_to_xterm_256(r, g, b));
                    }
                    if let Color::Rgb(r, g, b) = cell.bg {
                        cell.bg = Color::Indexed(rgb_to_xterm_256(r, g, b));
                    }
                }
            }
        }

        // Copy visible rows from temp buffer to frame buffer
        let frame_buf = frame.buffer_mut();
        for row in 0..visible_rows {
            let src_row = src_start + row;
            let dst_row = dst_y + row;
            if blocked.contains(&dst_row) {
                continue;
            }
            if src_row < img_height && dst_row < frame_buf.area.height {
                for col in 0..visible_cols {
                    let src_cell = &temp_buf[(col, src_row)];
                    let dst_cell = &mut frame_buf[(doc_area.x + x_offset + col, dst_row)];
                    *dst_cell = src_cell.clone();
                    // Kitty encodes an entire row (and possibly the transfer) in
                    // one cell. Counting the escape bytes as columns skips later prose.
                    if col == 0 && src_cell.symbol().contains('\x1b') {
                        dst_cell.set_diff_option(ratatui::buffer::CellDiffOption::ForcedWidth(
                            std::num::NonZeroU16::new(visible_cols)
                                .unwrap_or(std::num::NonZeroU16::MIN),
                        ));
                    }
                }
            }
        }
        crate::perf::log_event(
            "render.image.blit",
            format!(
                "src={source} src_start={src_start} dst_y={dst_y} rows={visible_rows} cols={visible_cols}"
            ),
        );
    }
}

fn rgb_to_xterm_256(r: u8, g: u8, b: u8) -> u8 {
    // Result is always 0-5, fits in u8
    #[allow(clippy::cast_possible_truncation)]
    let to_cube = |v: u8| ((u16::from(v) * 5) / 255) as u8;
    let ri = to_cube(r);
    let gi = to_cube(g);
    let bi = to_cube(b);
    16 + (36 * ri) + (6 * gi) + bi
}

#[test]
fn kitty_upload_follows_first_uncovered_row_and_preserves_prose() {
    use ratatui::backend::TestBackend;
    use ratatui_image::picker::{Picker, ProtocolType};

    let doc = crate::document::Document::parse_with_image_heights(
        "![](image.png)\n\n正文",
        &std::collections::HashMap::from([("image.png".to_owned(), 4)]),
    )
    .unwrap();
    let mut model = Model::new(std::path::PathBuf::new(), doc, (80, 24));
    model.help_visible = true;
    let mut picker = Picker::halfblocks();
    picker.set_protocol_type(ProtocolType::Kitty);
    let protocol = picker.new_resize_protocol(image::DynamicImage::new_rgba8(80, 80));
    model
        .image_protocols
        .insert("image.png".into(), (protocol, 20, 5));
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let frame = terminal
        .draw(|f| {
            let y = super::overlays::help_rect(f.area()).bottom() - 2;
            f.buffer_mut().set_string(0, y, "[Image]", Style::default());
            f.buffer_mut()
                .set_string(0, y + 4, "正文", Style::default());
            render_images(&mut model, f, Rect::new(0, y, 80, 5));
        })
        .unwrap();
    let y = super::overlays::help_rect(frame.buffer.area).bottom();
    assert_eq!(frame.buffer[(0, y - 2)].symbol(), " ");
    assert_eq!(frame.buffer[(36, y - 1)].symbol(), " ");
    let first = frame.buffer[(36, y)].symbol();
    assert!(first.contains("\x1b_G"));
    assert_eq!(first.matches('\u{10eeee}').count(), 8);
    assert_eq!(frame.buffer[(0, y + 2)].symbol(), "正");
}
