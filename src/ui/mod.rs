//! Terminal UI components.
//!
//! This module contains all UI-related code including:
//! - [`viewport`]: Scroll position and visible range management
//! - [`widgets`]: Ratatui widgets for rendering
//! - [`style`]: Theming and colors

pub mod style;
pub mod viewport;
pub mod widgets;

mod images;
mod overlays;
mod render;
mod selection;
mod status;

pub use overlays::{link_picker_content_top, link_picker_rect};
pub use render::line_number_width;
pub use render::{
    EDITOR_TAB_WIDTH, document_content_width, render, split_main_columns, visual_col_after,
};

pub const DOCUMENT_LEFT_PADDING: u16 = 2;
pub const TOC_WIDTH_PERCENT: u16 = 30;
pub const DOC_WIDTH_PERCENT: u16 = 70;

#[cfg(test)]
mod tests;

/// The same outer rectangle drives text, image placement and mouse mapping.
/// Reserve the normal two-cell inset, then center the reading column.
pub(crate) fn reading_area(area: ratatui::layout::Rect) -> ratatui::layout::Rect {
    const MEASURE: u16 = 96;
    if !crate::reader_mode() {
        return area;
    }
    let width = area
        .width
        .saturating_sub(DOCUMENT_LEFT_PADDING)
        .min(MEASURE + DOCUMENT_LEFT_PADDING)
        .max(area.width.min(4));
    ratatui::layout::Rect {
        x: area.x + area.width.saturating_sub(width + DOCUMENT_LEFT_PADDING) / 2,
        width,
        ..area
    }
}
