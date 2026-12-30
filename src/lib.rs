// Only allow lints that are either transitive-dependency noise or
// genuinely opinionated style choices that don't indicate real issues.
#![allow(
    // Transitive dependency version mismatches we can't control
    clippy::multiple_crate_versions,
    // module_name_repetitions is pure style preference (e.g. image::ImageRef)
    clippy::module_name_repetitions
)]

//! # Markless
//!
//! A terminal markdown viewer with image support.
//!
//! Markless renders markdown files in the terminal with:
//! - Syntax-highlighted code blocks
//! - Image support (Kitty, Sixel, half-block fallback)
//! - Table of contents sidebar
//! - File watching for live preview
//!
//! ## Architecture
//!
//! Markless uses The Elm Architecture (TEA) pattern:
//! - **Model**: Application state
//! - **Message**: Events and actions
//! - **Update**: Pure state transitions
//! - **View**: Render to terminal
//!
//! ## Modules
//!
//! - [`app`]: Main application loop and state
//! - [`document`]: Markdown parsing and rendering
//! - [`ui`]: Terminal UI components
//! - [`input`]: Event handling and keybindings
//! - [`highlight`]: Syntax highlighting
//! - [`image`]: Image loading and rendering
//! - [`watcher`]: File watching
//! - [`search`]: Search functionality

pub mod app;
pub mod config;
pub mod document;
pub mod editor;
mod fonts;
pub mod highlight;
mod html;
#[doc(hidden)]
pub use html::paint_stdin;
pub mod image;
pub mod input;
pub mod math;
pub mod mermaid;
mod native;
pub mod perf;
pub mod search;
pub mod svg;
pub mod term_query;
pub mod ui;
pub mod watcher;

/// Opt into the answer presentation used by the Rex adapter.
pub fn reader_mode() -> bool {
    static READER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READER.get_or_init(|| std::env::var_os("MARKLESS_READER").is_some_and(|v| v == "1"))
}

/// Re-export commonly used types
pub mod prelude {
    pub use crate::app::{App, Message, Model};
    pub use crate::document::Document;
    pub use crate::ui::viewport::Viewport;
}
