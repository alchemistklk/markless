use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Result;
use image::DynamicImage;
use ratatui_image::picker::{Picker, ProtocolType};

use crate::config::ImageMode;
use ratatui_image::protocol::StatefulProtocol;

use crate::document::{Document, HeadingRef};
use crate::editor::EditorBuffer;
use crate::image::ImageLoader;
use crate::ui::viewport::Viewport;

/// Hash a byte slice for content comparison.
pub(super) fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

use super::update::{closest_heading_to_line, refresh_search_matches};

/// The complete application state.
///
/// All state lives here - no global or scattered state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
struct Toast {
    level: ToastLevel,
    message: String,
    expires_at: Instant,
}

/// A directory entry shown in the browse-mode TOC.
#[derive(Debug, Clone)]
pub struct DirEntry {
    /// Display name (filename or "..")
    pub name: String,
    /// Full path to the entry
    pub path: PathBuf,
    /// Whether this entry is a directory
    pub is_dir: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionState {
    Pending,
    Dragging,
    Finalized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSelection {
    pub anchor: usize,
    pub active: usize,
    pub state: SelectionState,
}

pub struct Model {
    /// The loaded markdown document
    pub document: Document,
    /// Viewport managing scroll position
    pub viewport: Viewport,
    /// Path to the source file
    pub file_path: PathBuf,
    /// Local link origins, with scroll position and optional watched answer hash.
    pub(super) link_history: Vec<(PathBuf, usize, Option<u64>)>,
    pub(super) html_source: bool,
    pub(super) preview_offset: usize,
    pub(super) reader_root: Option<PathBuf>,
    pub(super) source_dir: Option<PathBuf>,
    /// Base directory for resolving relative image paths
    pub base_dir: PathBuf,
    /// Whether TOC sidebar is visible
    pub toc_visible: bool,
    /// Selected TOC entry index
    pub toc_selected: Option<usize>,
    /// Scroll offset for TOC viewport
    pub toc_scroll_offset: usize,
    /// Whether file watching is enabled
    pub watch_enabled: bool,
    /// Whether terminal mouse capture is enabled
    pub mouse_enabled: bool,
    /// Global config path shown in help
    pub config_global_path: Option<PathBuf>,
    /// Local override path shown in help
    pub config_local_path: Option<PathBuf>,
    /// Whether help overlay is visible
    pub help_visible: bool,
    /// Scroll offset for the help overlay
    pub help_scroll_offset: usize,
    /// URL currently hovered in the document pane (mouse capture mode)
    pub hovered_link_url: Option<String>,
    /// Pending visible-link picker items for quick follow (`o`)
    pub link_picker_items: Vec<crate::document::LinkRef>,
    toast: Option<Toast>,
    /// Current search query
    pub search_query: Option<String>,
    /// Rendered line indices that match the current search query
    pub(super) search_matches: Vec<usize>,
    /// Current selected match index inside `search_matches`
    pub(super) search_match_index: Option<usize>,
    /// Allow searching short (<3 char) queries after explicit Enter.
    pub(super) search_allow_short: bool,
    /// Whether the app should quit
    pub should_quit: bool,
    /// Focus: true = TOC, false = document
    pub toc_focused: bool,
    /// Image protocols for rendering (keyed by image src)
    /// Stores (protocol, `width_cols`, `height_rows`)
    pub image_protocols: HashMap<String, (StatefulProtocol, u16, u16)>,
    /// Cache of original images (before scaling) for fast resize
    pub(super) original_images: HashMap<String, DynamicImage>,
    /// Image picker for terminal rendering
    pub picker: Option<Picker>,
    /// Viewport width used when images were last scaled (for detecting resize)
    last_image_scale_width: u16,
    last_image_scale_height: u16,
    /// Reserved image heights in document layout (terminal rows)
    image_layout_heights: HashMap<String, usize>,
    pub(super) progressive: super::progressive::Progressive,
    /// True when a resize is pending and expensive work should be paused
    resize_pending: bool,
    /// Short cooldown used only for iTerm2 inline image placeholdering while scrolling
    image_scroll_cooldown_ticks: u8,
    /// Forced image rendering mode (overrides auto-detection)
    pub image_mode: Option<ImageMode>,
    /// Current line selection state (mouse drag)
    pub selection: Option<LineSelection>,
    /// Inclusive anchor and active cells for pointer selections in the reader.
    pub selection_columns: Option<(usize, usize)>,
    /// Whether inline images are enabled
    pub images_enabled: bool,
    /// Optional maximum content wrap width in columns
    pub wrap_width: Option<u16>,
    /// Whether directory browse mode is active
    pub browse_mode: bool,
    /// Current directory being browsed
    pub browse_dir: PathBuf,
    /// Directory entries shown in browse-mode TOC
    pub browse_entries: Vec<DirEntry>,
    /// Whether the editor is active (edit mode vs view mode)
    pub editor_mode: bool,
    /// The editor text buffer (populated when entering edit mode)
    pub editor_buffer: Option<EditorBuffer>,
    /// Scroll offset for the editor viewport (line index of first visible line)
    pub editor_scroll_offset: usize,
    /// Hash of the file on disk when edit mode was entered (for conflict detection)
    pub editor_disk_hash: Option<u64>,
    /// Whether the file on disk has changed since edit mode was entered
    pub editor_disk_conflict: bool,
    /// Set after first save attempt when disk conflict detected; allows second save to force
    pub save_confirmed: bool,
    /// Set after first quit attempt with unsaved editor changes; allows second quit to proceed
    pub quit_confirmed: bool,
    /// Set after first Esc press with unsaved editor changes; allows second Esc to discard
    pub exit_confirmed: bool,
    /// External editor command (e.g. "hx", "vim", "emacsclient -t")
    pub external_editor: Option<String>,
    /// Signals that ratatui's internal buffer is stale and `terminal.clear()` must
    /// be called before the next draw (e.g. after returning from an external process).
    pub needs_full_redraw: bool,
    /// Mermaid source texts that failed to render; these fall back to code blocks.
    pub failed_mermaid_srcs: HashSet<String>,
    /// Math source texts that failed to render; these fall back to text blocks.
    pub failed_math_srcs: HashSet<String>,
    /// Disable inline (Unicode) math, rendering as images instead.
    pub no_inline_math: bool,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model")
            .field("file_path", &self.file_path)
            .field("toc_visible", &self.toc_visible)
            .field("watch_enabled", &self.watch_enabled)
            .field("editor_mode", &self.editor_mode)
            .field("external_editor", &self.external_editor)
            .field("failed_mermaid_srcs", &self.failed_mermaid_srcs.len())
            .finish_non_exhaustive()
    }
}

impl Model {
    /// Create a new model with default settings.
    pub fn new(file_path: PathBuf, document: Document, terminal_size: (u16, u16)) -> Self {
        let total_lines = document.line_count();
        let base_dir = file_path
            .parent()
            .map_or_else(|| PathBuf::from("."), std::path::Path::to_path_buf);

        Self {
            document,
            viewport: Viewport::new(
                terminal_size.0,
                terminal_size.1.saturating_sub(1),
                total_lines,
            ),
            file_path,
            link_history: Vec::new(),
            html_source: false,
            preview_offset: 0,
            reader_root: None,
            source_dir: None,
            base_dir: base_dir.clone(),
            toc_visible: false,
            toc_selected: None,
            toc_scroll_offset: 0,
            watch_enabled: false,
            mouse_enabled: true,
            config_global_path: None,
            config_local_path: None,
            help_visible: false,
            help_scroll_offset: 0,
            hovered_link_url: None,
            link_picker_items: Vec::new(),
            toast: None,
            search_query: None,
            search_matches: Vec::new(),
            search_match_index: None,
            search_allow_short: false,
            should_quit: false,
            toc_focused: false,
            image_protocols: HashMap::new(),
            original_images: HashMap::new(),
            picker: None,
            last_image_scale_height: 0,
            last_image_scale_width: terminal_size.0,
            image_layout_heights: HashMap::new(),
            progressive: super::progressive::Progressive::default(),
            resize_pending: false,
            image_scroll_cooldown_ticks: 0,
            image_mode: None,
            selection: None,
            selection_columns: None,
            images_enabled: true,
            wrap_width: None,
            browse_mode: false,
            browse_dir: base_dir,
            browse_entries: Vec::new(),
            editor_mode: false,
            editor_buffer: None,
            editor_scroll_offset: 0,
            editor_disk_hash: None,
            editor_disk_conflict: false,
            save_confirmed: false,
            quit_confirmed: false,
            exit_confirmed: false,
            external_editor: None,
            needs_full_redraw: false,
            failed_mermaid_srcs: HashSet::new(),
            failed_math_srcs: HashSet::new(),
            no_inline_math: false,
        }
    }

    /// Set the image picker.
    #[must_use]
    pub fn with_picker(mut self, picker: Option<Picker>) -> Self {
        self.picker = picker;
        self
    }

    /// Whether mermaid diagrams should be rendered as images.
    ///
    /// True only when images are enabled and the terminal supports a real
    /// graphics protocol (Kitty, Sixel, iTerm2) — not half-block fallback.
    fn has_real_image_protocol(&self) -> bool {
        if !self.images_enabled {
            return false;
        }
        let Some(picker) = &self.picker else {
            return false;
        };
        !matches!(picker.protocol_type(), ProtocolType::Halfblocks)
    }

    /// Whether mermaid diagrams should be rendered as images.
    pub fn should_render_mermaid_as_images(&self) -> bool {
        self.has_real_image_protocol()
    }

    /// Whether math blocks should be rendered as images.
    pub fn should_render_math_as_images(&self) -> bool {
        self.has_real_image_protocol()
    }

    /// Load images that are near the viewport (lazy loading with lookahead).
    pub fn load_nearby_images(&mut self) {
        self.progressive.pending = false;
        if self.resize_pending {
            crate::perf::log_event("image.load_nearby.skip", "resize_pending=true");
            return;
        }
        if !self.images_enabled {
            crate::perf::log_event("image.load_nearby.skip", "images_enabled=false");
            return;
        }
        self.sync_reader_cells();
        if self.use_progressive_images() {
            self.load_article_images();
            if self
                .progressive
                .markdown
                .as_ref()
                .is_none_or(|assets| !assets.has_fallback)
            {
                return;
            }
        }
        let Some(picker) = &self.picker else { return };

        let current_width = if crate::reader_mode() {
            self.layout_width()
        } else {
            self.viewport.width()
        };
        let width_changed = self.last_image_scale_width != current_width
            || (crate::reader_mode() && self.last_image_scale_height != self.viewport.height());
        self.last_image_scale_height = self.viewport.height();
        let use_halfblocks = matches!(picker.protocol_type(), ProtocolType::Halfblocks);
        let quantize_halfblocks = use_halfblocks && !crate::image::supports_truecolor_terminal();
        if width_changed {
            self.last_image_scale_width = current_width;
        }

        let font_size = picker.font_size();
        let reader_graphics = crate::reader_mode() && !use_halfblocks;
        // The Rex text em is about 3/4 of a cell. Typst subscripts use 70%
        // of the math em. SVG converts Typst points to CSS pixels at 96 dpi.
        let em = f64::from(font_size.1.max(1)) * 0.75;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        // target_width_cols is always positive and within u16 range (65% of a u16).
        let target_width_cols = if crate::reader_mode() {
            current_width.saturating_sub(4).max(1)
        } else {
            (f32::from(current_width) * 0.65) as u16
        };
        let target_width_px = u32::from(target_width_cols) * u32::from(font_size.0);

        let diagram = |text: &str| {
            if reader_graphics {
                crate::svg::rasterize_scaled(
                    &crate::mermaid::render_to_svg(text)?,
                    target_width_px,
                    Some(em / 14.0),
                )
            } else {
                crate::mermaid::render_to_image(text, target_width_px)
            }
        };
        let equation = |text: &str| {
            if reader_graphics {
                crate::svg::rasterize_scaled(
                    &crate::math::render_to_svg(text)?,
                    target_width_px,
                    Some(em / (16.0 * (96.0 / 72.0) * 0.7)),
                )
            } else {
                crate::math::render_to_image(text, target_width_px)
            }
        };

        let reader = crate::reader_mode();
        let height = usize::from(self.viewport.height());
        let lookahead = if reader { height / 2 } else { height * 2 };
        let vp_start = self.viewport.offset();
        let vp_end = vp_start + height;
        let load_start = vp_start.saturating_sub(lookahead);
        let load_end = vp_end + lookahead;

        // Collect image refs to process (avoid borrow issues)
        let mut images_to_process: Vec<_> = self
            .document
            .images()
            .iter()
            .filter(|img_ref| {
                let img_start = img_ref.line_range.start;
                let img_end = img_ref.line_range.end;
                img_end > load_start && img_start < load_end
            })
            .map(|image| {
                let offscreen =
                    image.line_range.end <= vp_start || image.line_range.start >= vp_end;
                (offscreen, image.src.clone())
            })
            .collect();
        if reader {
            // Visible images take priority over prefetch, including repeated references.
            images_to_process.sort_by_key(|(offscreen, _)| *offscreen);
            let mut keep = HashSet::new();
            // The worker owns resize invalidation for the images it manages.
            // Keep both kinds of image in the shared viewport cache.
            let managed = |src: &str| {
                self.progressive
                    .markdown
                    .as_ref()
                    .is_some_and(|assets| assets.dimensions(src).is_some())
            };
            images_to_process.retain(|(_, src)| keep.insert(src.clone()) && !managed(src));
            self.image_protocols
                .retain(|src, _| keep.contains(src) && (!width_changed || managed(src)));
            self.original_images.retain(|src, _| {
                let rerender = reader_graphics
                    && width_changed
                    && (src.starts_with("html://")
                        || src.starts_with("math://")
                        || src.starts_with("mermaid://"));
                !rerender && keep.contains(src)
            });
        }
        crate::perf::log_event(
            "image.load_nearby.begin",
            format!(
                "viewport={}..{} lookahead={} width={} target_cols={} candidates={}",
                vp_start,
                vp_end,
                lookahead,
                current_width,
                target_width_cols,
                images_to_process.len()
            ),
        );

        let loader = ImageLoader::new(self.base_dir.clone());
        let mut mermaid_failed = false;
        let mut math_failed = false;

        let mut processed = 0;
        let mut height_changed = false;
        for (_, src) in images_to_process {
            // Check if we need to load/reload this image's protocol
            let needs_protocol = match self.image_protocols.get(&src) {
                None => true,
                Some((_, w, _)) => width_changed && *w != target_width_cols,
            };

            if needs_protocol {
                // Count successes so missing files cannot starve later images.
                if reader && processed >= 2 {
                    self.progressive.pending = true;
                    break;
                }
                let html = src.starts_with("html://");
                let vector = html || src.starts_with("math://") || src.starts_with("mermaid://");
                // Try to get original image from cache, or load/render
                let original: Option<DynamicImage> =
                    if let Some(img) = self.original_images.get(&src) {
                        Some(img.clone())
                    } else if html || src.starts_with("mermaid://") {
                        let sources = if html {
                            self.document.html_sources()
                        } else {
                            self.document.mermaid_sources()
                        };
                        if let Some(text) = sources.get(&src) {
                            let result = if html {
                                crate::html::render(text, target_width_px, font_size.1)
                            } else {
                                diagram(text)
                            };
                            match result {
                                Ok(img) => {
                                    self.original_images.insert(src.clone(), img.clone());
                                    Some(img)
                                }
                                Err(e) => {
                                    crate::perf::log_event(
                                        "diagram.render.error",
                                        format!("src={src} err={e}"),
                                    );
                                    if self.failed_mermaid_srcs.insert(text.clone()) {
                                        mermaid_failed = true;
                                    }
                                    None
                                }
                            }
                        } else {
                            None
                        }
                    } else if src.starts_with("math://") {
                        let math_text = self.document.math_sources().get(&src).cloned();
                        if let Some(math_text) = math_text {
                            match equation(&math_text) {
                                Ok(img) => {
                                    self.original_images.insert(src.clone(), img.clone());
                                    Some(img)
                                }
                                Err(e) => {
                                    crate::perf::log_event(
                                        "math.render.error",
                                        format!("src={src} err={e}"),
                                    );
                                    if self.failed_math_srcs.insert(math_text) {
                                        math_failed = true;
                                    }
                                    None
                                }
                            }
                        } else {
                            None
                        }
                    } else if let Some(img) = loader.load_sync(&src) {
                        self.original_images.insert(src.clone(), img.clone());
                        Some(img)
                    } else {
                        None
                    };

                if let Some(img) = original {
                    // Scale to fit target width, preserving aspect ratio.
                    // For math images, don't upscale — they're already rendered
                    // at the right size for their content.
                    let natural = src.starts_with("math://") || (reader_graphics && vector);
                    let effective_width = if natural {
                        img.width().min(target_width_px)
                    } else {
                        target_width_px
                    };
                    let scale = f64::from(effective_width) / f64::from(img.width());
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // Scaled image height is always positive and well within u32 range.
                    let scaled_height_px = (f64::from(img.height()) * scale) as u32;

                    let inline = reader && !vector;
                    let (cols, rows) = super::figure::figure_size(
                        (img.width(), img.height()),
                        font_size,
                        current_width,
                        self.viewport.height(),
                    );
                    let (scaled_width, scaled_height) = if inline {
                        (
                            (u32::from(cols) * u32::from(font_size.0)).min(img.width()),
                            (u32::from(rows) * u32::from(font_size.1)).min(img.height()),
                        )
                    } else {
                        (effective_width, scaled_height_px)
                    };
                    let mut scaled = img.resize(
                        scaled_width.max(1),
                        scaled_height.max(1),
                        if inline {
                            image::imageops::FilterType::Triangle
                        } else if use_halfblocks {
                            image::imageops::FilterType::CatmullRom
                        } else {
                            image::imageops::FilterType::Nearest
                        },
                    );
                    if quantize_halfblocks {
                        scaled = crate::image::quantize_to_ansi256(&scaled);
                    }

                    let protocol = picker.new_resize_protocol(scaled);
                    // For math, use the image's natural column width so the
                    // protocol doesn't stretch a small equation to fill the
                    // full viewport width.
                    #[allow(clippy::cast_possible_truncation)]
                    let render_cols = if inline {
                        cols
                    } else if natural {
                        let cols = effective_width / u32::from(font_size.0);
                        (cols.max(1) as u16).min(target_width_cols)
                    } else {
                        target_width_cols
                    };
                    let (width_cols, height_rows) = if inline {
                        (cols, rows)
                    } else {
                        protocol_render_size(&protocol, render_cols)
                    };
                    processed += 1;
                    if reader {
                        // Evict pixels independently of the measured document layout.
                        let rows = usize::from(height_rows);
                        height_changed |=
                            self.image_layout_heights.insert(src.clone(), rows) != Some(rows);
                    }
                    self.image_protocols
                        .insert(src.clone(), (protocol, width_cols, height_rows));
                    crate::perf::log_event(
                        "image.load_nearby.protocol",
                        format!(
                            "src={src} width_cols={width_cols} height_rows={height_rows} width_changed={width_changed} halfblocks={use_halfblocks} ansi256={quantize_halfblocks}"
                        ),
                    );
                }
            }
        }

        if mermaid_failed {
            self.show_toast(
                ToastLevel::Warning,
                "Diagram or HTML render failed, showing source",
            );
        }
        if math_failed {
            self.show_toast(ToastLevel::Warning, "Math render failed, showing text");
        }

        if reader {
            if mermaid_failed || math_failed || height_changed {
                self.reflow_layout();
                // Reflow can bring new references into the viewport.
                self.progressive.pending = true;
            }
            return;
        }

        let current_layout_heights: HashMap<String, usize> = self
            .image_protocols
            .iter()
            .map(|(src, (_, _, height_rows))| (src.clone(), *height_rows as usize))
            .collect();

        if mermaid_failed || math_failed || current_layout_heights != self.image_layout_heights {
            if current_layout_heights != self.image_layout_heights {
                crate::perf::log_event(
                    "image.layout.reflow",
                    format!(
                        "old={} new={}",
                        self.image_layout_heights.len(),
                        current_layout_heights.len()
                    ),
                );
            }
            self.image_layout_heights = current_layout_heights;
            self.reflow_layout();
        }
    }

    /// Ensure hex lines are cached for the current viewport with overscan.
    pub fn ensure_hex_overscan(&mut self) {
        let height = self.viewport.height() as usize;
        let extra = height * 2;
        let start = self.viewport.offset().saturating_sub(extra);
        let end = (self.viewport.offset() + height + extra).min(self.document.line_count());
        self.document.ensure_hex_lines_for_range(start..end);
    }

    pub fn ensure_highlight_overscan(&mut self) {
        let height = self.viewport.height() as usize;
        let extra = height * 2;
        let start = self.viewport.offset().saturating_sub(extra);
        let end = (self.viewport.offset() + height + extra).min(self.document.line_count());
        self.document.ensure_highlight_for_range(start..end);
    }

    pub const fn tick_image_scroll_cooldown(&mut self) {
        self.image_scroll_cooldown_ticks = self.image_scroll_cooldown_ticks.saturating_sub(1);
    }

    pub const fn is_image_scroll_settling(&self) -> bool {
        self.image_scroll_cooldown_ticks > 0
    }

    pub(super) const fn bump_image_scroll_cooldown(&mut self) {
        self.image_scroll_cooldown_ticks = 3;
    }

    pub(super) const fn set_resize_pending(&mut self, pending: bool) {
        self.resize_pending = pending;
    }

    pub const fn search_match_count(&self) -> usize {
        self.search_matches.len()
    }

    pub fn current_search_match(&self) -> Option<(usize, usize)> {
        self.search_match_index
            .map(|idx| (idx + 1, self.search_matches.len()))
    }

    pub(super) fn layout_width(&self) -> u16 {
        let terminal_width = self.max_doc_width();
        match self.wrap_width {
            Some(w) if w > 0 => terminal_width.min(w),
            _ => terminal_width,
        }
    }

    /// The maximum width any document element can occupy — the full document
    /// area in the terminal, ignoring `--wrap-width`. Elements that don't
    /// word-wrap (code blocks, tables) use this as their upper bound so the
    /// user's prose-wrap preference doesn't truncate them.
    pub(super) fn max_doc_width(&self) -> u16 {
        crate::ui::document_content_width(self.viewport.width(), self.toc_visible)
    }

    pub(super) const fn toc_visible_rows(&self) -> usize {
        // TOC uses full frame height with a 1-cell border at top/bottom.
        self.viewport.height().saturating_sub(1) as usize
    }

    /// Number of entries in the TOC pane (browse entries or headings).
    pub fn toc_entry_count(&self) -> usize {
        if self.browse_mode {
            self.browse_entries.len()
        } else {
            self.document.headings().len()
        }
    }

    pub(super) fn max_toc_scroll_offset(&self) -> usize {
        self.toc_entry_count()
            .saturating_sub(self.toc_visible_rows())
    }

    pub(super) fn clamp_toc_to_heading_bounds(&mut self) {
        let Some(max_heading_idx) = self.document.headings().len().checked_sub(1) else {
            self.toc_selected = None;
            self.toc_scroll_offset = 0;
            return;
        };

        if let Some(selected) = self.toc_selected {
            self.toc_selected = Some(selected.min(max_heading_idx));
        }
        self.toc_scroll_offset = self.toc_scroll_offset.min(self.max_toc_scroll_offset());
    }

    pub(super) fn restore_focused_toc_selection(&mut self, old_selected: Option<&HeadingRef>) {
        let headings = self.document.headings();
        if headings.is_empty() {
            self.toc_selected = None;
            self.toc_scroll_offset = 0;
            return;
        }

        let selected = old_selected
            .and_then(|old| {
                old.id.as_ref().and_then(|old_id| {
                    headings
                        .iter()
                        .position(|heading| heading.id.as_ref() == Some(old_id))
                })
            })
            .or_else(|| {
                old_selected.and_then(|old| {
                    headings
                        .iter()
                        .position(|heading| heading.level == old.level && heading.text == old.text)
                })
            })
            .unwrap_or(0);

        self.toc_selected = Some(selected);
        self.toc_scroll_offset = selected.min(self.max_toc_scroll_offset());
    }

    pub(super) fn sync_toc_to_viewport(&mut self) {
        let Some(selected) =
            closest_heading_to_line(self.document.headings(), self.viewport.offset())
        else {
            self.toc_selected = None;
            self.toc_scroll_offset = 0;
            return;
        };
        self.toc_selected = Some(selected);
        self.toc_scroll_offset = selected.min(self.max_toc_scroll_offset());
    }

    pub(super) fn reflow_layout(&mut self) {
        // Hex mode documents have fixed-width layout — no reflow needed.
        if self.document.is_hex_mode() {
            return;
        }
        self.reparse_document();
    }

    /// Re-parse the current document from its stored source.
    ///
    /// Shared implementation for `reflow_layout` (on resize / image height
    /// changes) and the mermaid-failure fallback path.
    fn reparse_document(&mut self) {
        let wrap_width = self.layout_width();
        let max_width = self.max_doc_width();
        let mermaid = self.should_render_mermaid_as_images();
        let math = self.should_render_math_as_images();
        if let Some(images) = &self.progressive.markdown {
            // Preserve rows measured by the compatibility renderer, including
            // offscreen figures whose pixels have already been evicted.
            self.image_layout_heights
                .retain(|src, _| images.dimensions(src).is_none());
            self.image_layout_heights
                .extend(self.article_heights(images));
        }
        let parsed = if let Some(article) = &self.document.article {
            if self.html_source {
                let mut source = Document::from_plain_text(&article.original);
                source.article = Some(article.clone());
                Ok(source)
            } else {
                let heights = self.article_heights(&article.images);
                Ok(article.layout(wrap_width, max_width, &heights))
            }
        } else {
            Document::parse_with_all_options_widths(
                self.document.source(),
                wrap_width,
                max_width,
                &self.image_layout_heights,
                &crate::document::DiagramRenderOpts {
                    html_as_images: mermaid && crate::reader_mode() && !self.html_source,
                    mermaid_as_images: mermaid,
                    failed_mermaid_srcs: &self.failed_mermaid_srcs,
                    math_as_images: math,
                    failed_math_srcs: &self.failed_math_srcs,
                    no_inline_math: self.no_inline_math,
                },
            )
        };
        if let Ok(document) = parsed {
            if crate::reader_mode() {
                self.viewport.reflow_reader(&self.document, &document);
                self.clear_selection();
            } else {
                self.viewport.set_total_lines(document.line_count());
            }
            self.document = document;
            self.toc_scroll_offset = self.toc_scroll_offset.min(self.max_toc_scroll_offset());
            let allow_short = self.search_allow_short;
            refresh_search_matches(self, false, allow_short);
            self.clamp_selection();
        }
    }

    /// Scan a directory and populate `browse_entries`.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be read or an entry's
    /// file type cannot be determined.
    pub fn load_directory(&mut self, dir: &Path) -> Result<()> {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        self.browse_dir.clone_from(&dir);
        self.browse_entries.clear();

        // Add parent directory entry
        self.browse_entries.push(DirEntry {
            name: "..".to_string(),
            path: dir.parent().unwrap_or(&dir).to_path_buf(),
            is_dir: true,
        });

        let mut dirs = Vec::new();
        let mut files = Vec::new();

        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            // Skip hidden files/dirs
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let is_dir = entry.file_type()?.is_dir();
            if is_dir {
                dirs.push(DirEntry { name, path, is_dir });
            } else {
                files.push(DirEntry {
                    name,
                    path,
                    is_dir: false,
                });
            }
        }

        dirs.sort_by_key(|a| a.name.to_lowercase());
        files.sort_by_key(|a| a.name.to_lowercase());

        self.browse_entries.extend(dirs);
        self.browse_entries.extend(files);
        self.toc_scroll_offset = 0;

        Ok(())
    }

    /// Build a `Document` from raw file bytes, respecting current mermaid and
    /// image-layout settings.
    fn document_from_bytes(&self, path: &Path, raw_bytes: Vec<u8>) -> Result<Document> {
        let wrap_width = self.layout_width();
        let max_width = self.max_doc_width();
        if crate::document::is_binary(&raw_bytes) || crate::document::is_image_file(path) {
            return Ok(crate::document::prepare_document_from_bytes_with_widths(
                path, raw_bytes, wrap_width, max_width,
            ));
        }
        let text = match String::from_utf8(raw_bytes) {
            Ok(s) => s,
            Err(e) => e.to_string(),
        };
        let is_md = is_markdown_ext(&path.to_string_lossy());
        let content = crate::document::prepare_content(path, text.clone());
        if crate::reader_mode()
            && let Some(article) = crate::document::article::Article::parse(path, &content)
        {
            return Ok(article.layout(
                wrap_width,
                max_width,
                &self.article_heights(&article.images),
            ));
        }
        let was_wrapped = content != text;
        // Use the markdown parser for .md files and for files that
        // prepare_content wrapped in code fences (code/csv/image).
        // Everything else is plain text — render verbatim.
        if is_md || was_wrapped {
            Document::parse_with_all_options_widths(
                &content,
                wrap_width,
                max_width,
                &self.image_layout_heights,
                &crate::document::DiagramRenderOpts {
                    html_as_images: self.has_real_image_protocol()
                        && crate::reader_mode()
                        && !self.html_source,
                    mermaid_as_images: self.should_render_mermaid_as_images(),
                    failed_mermaid_srcs: &self.failed_mermaid_srcs,
                    math_as_images: self.should_render_math_as_images(),
                    failed_math_srcs: &self.failed_math_srcs,
                    no_inline_math: self.no_inline_math,
                },
            )
        } else {
            Ok(Document::from_plain_text(&content))
        }
    }

    /// Load a file into the document area.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or the document
    /// fails to parse.
    pub fn load_file(&mut self, path: &Path) -> Result<()> {
        let raw_bytes = std::fs::read(path)?;
        let document = self.document_from_bytes(path, raw_bytes)?;
        self.file_path = path.to_path_buf();
        self.base_dir = path
            .parent()
            .map_or_else(|| PathBuf::from("."), std::path::Path::to_path_buf);
        self.document = document;

        self.html_source = false;
        self.preview_offset = 0;
        self.progressive = super::progressive::Progressive::default();
        // Clear image caches for old file
        self.image_protocols.clear();
        self.original_images.clear();
        self.image_layout_heights.clear();
        self.failed_mermaid_srcs.clear();

        self.viewport.set_total_lines(self.document.line_count());
        self.viewport.go_to_top();
        self.toc_scroll_offset = self.toc_scroll_offset.min(self.max_toc_scroll_offset());
        let allow_short = self.search_allow_short;
        refresh_search_matches(self, false, allow_short);
        self.clamp_selection();
        Ok(())
    }

    /// Return the index and path of the first viewable file in `browse_entries`,
    /// preferring markdown files over other types.
    pub fn first_viewable_file_index(&self) -> Option<(usize, PathBuf)> {
        // Prefer markdown files
        if let Some((idx, entry)) = self
            .browse_entries
            .iter()
            .enumerate()
            .find(|(_, e)| !e.is_dir && is_markdown_ext(&e.name))
        {
            return Some((idx, entry.path.clone()));
        }
        // Fall back to first non-directory entry
        self.browse_entries
            .iter()
            .enumerate()
            .find(|(_, e)| !e.is_dir)
            .map(|(idx, e)| (idx, e.path.clone()))
    }

    /// Whether the current file can be edited.
    ///
    /// Returns `true` only for files whose extension (or filename) is in
    /// the text-editable whitelist or is recognized by syntect, AND whose
    /// content is not binary (hex mode).  All other files are rejected.
    pub fn can_edit(&self) -> bool {
        crate::document::is_editable_file(&self.file_path) && !self.document.is_hex_mode()
    }

    /// Whether the editor has unsaved changes.
    pub fn editor_is_dirty(&self) -> bool {
        self.editor_mode
            && self
                .editor_buffer
                .as_ref()
                .is_some_and(crate::editor::EditorBuffer::is_dirty)
    }

    /// Hash the contents of a file on disk, returning `None` if the file can't be read.
    pub fn file_disk_hash(&self) -> Option<u64> {
        let bytes = std::fs::read(&self.file_path).ok()?;
        Some(hash_bytes(&bytes))
    }

    pub(super) fn watched_answer_hash(&self) -> Option<u64> {
        (self.watch_enabled && self.reader_root.as_ref() == Some(&self.file_path))
            .then(|| hash_bytes(self.document.source().as_bytes()))
    }

    pub(super) fn show_toast(&mut self, level: ToastLevel, message: impl Into<String>) {
        self.toast = Some(Toast {
            level,
            message: message.into(),
            expires_at: Instant::now() + Duration::from_secs(4),
        });
    }

    pub(super) fn expire_toast(&mut self, now: Instant) -> bool {
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| toast.expires_at <= now)
        {
            self.toast = None;
            return true;
        }
        false
    }

    pub fn active_toast(&self) -> Option<(&str, ToastLevel)> {
        self.toast
            .as_ref()
            .map(|toast| (toast.message.as_str(), toast.level))
    }

    pub const fn link_picker_active(&self) -> bool {
        !self.link_picker_items.is_empty()
    }

    /// Invalidate cached mermaid images whose source text changed between
    /// the old and new document. Entries whose source is identical are kept.
    pub(super) fn invalidate_changed_mermaid_caches(
        &mut self,
        old_sources: &HashMap<String, String>,
        new_sources: &HashMap<String, String>,
    ) {
        for (key, old_text) in old_sources {
            let changed = new_sources.get(key) != Some(old_text);
            if changed {
                self.original_images.remove(key);
                self.image_protocols.remove(key);
                self.image_layout_heights.remove(key);
            }
        }
    }

    pub(super) fn reload_from_disk(&mut self) -> Result<()> {
        let old_selected_heading = if !self.browse_mode && self.toc_focused {
            self.toc_selected
                .and_then(|selected| self.document.headings().get(selected))
                .cloned()
        } else {
            None
        };
        let old_html = self.document.html_sources().clone();
        let old_mermaid_sources = self.document.mermaid_sources().clone();
        let old_math_sources = self.document.math_sources().clone();
        let raw_bytes = std::fs::read(&self.file_path)?;
        let path = self.file_path.clone();
        let document = self.document_from_bytes(&path, raw_bytes)?;
        self.document = document;

        self.progressive = super::progressive::Progressive::default();
        self.image_protocols
            .retain(|key, _| !key.starts_with("article://"));
        if self.document.article.is_some() && self.html_source {
            self.reflow_layout();
        }
        // Invalidate cached mermaid/math images whose source text changed.
        let new_html = self.document.html_sources().clone();
        self.invalidate_changed_mermaid_caches(&old_html, &new_html);
        let new_mermaid_sources = self.document.mermaid_sources().clone();
        self.invalidate_changed_mermaid_caches(&old_mermaid_sources, &new_mermaid_sources);
        let new_math_sources = self.document.math_sources().clone();
        self.invalidate_changed_mermaid_caches(&old_math_sources, &new_math_sources);

        // Drop cached image entries that are no longer present in the document.
        let valid_images: std::collections::HashSet<_> = self
            .document
            .images()
            .iter()
            .map(|img| img.src.clone())
            .collect();
        self.image_protocols
            .retain(|src, _| valid_images.contains(src));
        self.original_images
            .retain(|src, _| valid_images.contains(src));
        self.image_layout_heights
            .retain(|src, _| valid_images.contains(src));

        self.viewport.set_total_lines(self.document.line_count());
        if !self.browse_mode {
            if self.toc_focused {
                self.restore_focused_toc_selection(old_selected_heading.as_ref());
            } else {
                self.clamp_toc_to_heading_bounds();
            }
        }
        self.toc_scroll_offset = self.toc_scroll_offset.min(self.max_toc_scroll_offset());
        let allow_short = self.search_allow_short;
        refresh_search_matches(self, false, allow_short);
        self.clamp_selection();
        if self.toc_visible && !self.toc_focused {
            self.sync_toc_to_viewport();
        }
        Ok(())
    }

    pub fn selection_range(&self) -> Option<std::ops::RangeInclusive<usize>> {
        let selection = self.selection?;
        let line_count = self.document.line_count();
        if line_count == 0 {
            return None;
        }
        let max = line_count.saturating_sub(1);
        let start = selection.anchor.min(selection.active).min(max);
        let end = selection.anchor.max(selection.active).min(max);
        Some(start..=end)
    }

    /// Half-open display columns, in document order even for backwards drags.
    pub fn selected_columns(&self, line: usize) -> Option<std::ops::Range<usize>> {
        let rows = self.selection_range()?;
        if !rows.contains(&line) {
            return None;
        }
        let Some((anchor, active)) = self.selection_columns else {
            return Some(0..usize::MAX);
        };
        let selection = self.selection?;
        let (start, end) = if rows.start() == rows.end() {
            (anchor.min(active), anchor.max(active))
        } else if selection.anchor < selection.active {
            (anchor, active)
        } else {
            (active, anchor)
        };
        let left = if line == *rows.start() { start } else { 0 };
        let right = if line == *rows.end() {
            end.saturating_add(1)
        } else {
            usize::MAX
        };
        Some(left..right)
    }

    pub fn selected_text(&self) -> Option<(String, usize)> {
        let range = self.selection_range()?;
        let mut lines = Vec::new();
        for idx in range {
            if self.selection_columns.is_some() {
                if let Some(line) = self.document.line_at(idx)
                    && let Some(text) = selected_cells(line, self.selected_columns(idx)?)
                {
                    lines.push(text);
                }
                continue;
            }
            // Code block body lines: copy the original source, not the
            // (possibly truncated, frame-decorated) rendered text.
            if let Some(raw) = self.document.code_block_raw_line(idx) {
                lines.push(raw.to_string());
                continue;
            }
            if let Some(line) = self.document.line_at(idx) {
                let link_refs: Vec<_> = self
                    .document
                    .links()
                    .iter()
                    .filter(|link| link.line == idx && !link.url.starts_with("footnote:"))
                    .collect();
                if let Some(text) = clean_selected_line(line, &link_refs) {
                    lines.push(text);
                }
            }
        }
        if lines.is_empty()
            || (self.selection_columns.is_some() && lines.iter().all(String::is_empty))
        {
            return None;
        }
        let count = lines.len();
        Some((lines.join("\n"), count))
    }

    pub fn selection_dragging(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|sel| sel.state == SelectionState::Dragging)
    }

    pub const fn clear_selection(&mut self) {
        self.selection = None;
        self.selection_columns = None;
    }

    fn clamp_selection(&mut self) {
        let Some(selection) = self.selection else {
            self.selection_columns = None;
            return;
        };
        let line_count = self.document.line_count();
        if line_count == 0 {
            self.clear_selection();
            return;
        }
        let max = line_count.saturating_sub(1);
        let clamped = LineSelection {
            anchor: selection.anchor.min(max),
            active: selection.active.min(max),
            state: selection.state,
        };
        self.selection = Some(clamped);
    }
}

fn selected_cells(
    line: &crate::document::RenderedLine,
    cols: std::ops::Range<usize>,
) -> Option<String> {
    use crate::document::LineType;
    use unicode_segmentation::UnicodeSegmentation;
    use unicode_width::UnicodeWidthStr;

    let mut text = line.content();
    let mut column = 0;
    match line.line_type() {
        LineType::Image => return None,
        LineType::CodeBlock if text.starts_with(['┌', '└']) => return None,
        LineType::CodeBlock => {
            // Framed code stores the left border and right padding in separate spans.
            if let Some([first, .., last]) = line.spans()
                && first.text() == "│ "
                && last.text().ends_with(" │")
            {
                column = first.text().width();
                text = text.strip_prefix(first.text())?.strip_suffix(last.text())?;
            }
        }
        _ => {}
    }
    let mut result = String::new();
    for cluster in text.graphemes(true) {
        if column >= cols.end {
            break;
        }
        let width = cluster.width();
        column += width;
        if width > 0 && column > cols.start {
            result.push_str(cluster);
        }
    }
    Some(result)
}

#[test]
fn selected_cells_keep_clusters_and_skip_images() {
    use crate::document::{LineType, RenderedLine};

    let line = RenderedLine::new("a界e\u{301}👩‍💻z".into(), LineType::Paragraph);
    assert_eq!(selected_cells(&line, 2..5).as_deref(), Some("界e\u{301}👩‍💻"));
    let image = RenderedLine::new("loading".into(), LineType::Image);
    assert_eq!(selected_cells(&image, 0..usize::MAX), None);
}

#[test]
fn selected_cells_exclude_code_frames_and_preserve_indentation() {
    let document = Document::parse_with_layout("```\n  abc\n```", 80).unwrap();
    let line = (0..document.line_count())
        .filter_map(|idx| document.line_at(idx))
        .find(|line| line.content().contains("abc"))
        .unwrap();
    assert_eq!(
        selected_cells(line, 0..usize::MAX).as_deref(),
        Some("  abc")
    );
    assert_eq!(selected_cells(line, 5..7).as_deref(), Some("bc"));
}

#[test]
fn selected_columns_follow_drag_direction_and_clear() {
    let mut model = Model {
        document: Document::parse("first\n\nsecond").unwrap(),
        selection: Some(LineSelection {
            anchor: 2,
            active: 0,
            state: SelectionState::Finalized,
        }),
        selection_columns: Some((1, 3)),
        ..Model::default()
    };
    assert_eq!(model.selected_columns(0), Some(3..usize::MAX));
    assert_eq!(model.selected_columns(1), Some(0..usize::MAX));
    assert_eq!(model.selected_columns(2), Some(0..2));
    assert_eq!(model.selected_columns(3), None);
    assert_eq!(model.selected_text(), Some(("st\n\nse".into(), 3)));
    model.clear_selection();
    assert_eq!(model.selection_columns, None);
}

fn protocol_render_size(
    protocol: &ratatui_image::protocol::StatefulProtocol,
    target_width_cols: u16,
) -> (u16, u16) {
    use ratatui::layout::Rect;
    use ratatui_image::Resize;
    let resize = if matches!(
        protocol.protocol_type(),
        ratatui_image::protocol::StatefulProtocolType::Halfblocks(_)
    ) {
        Resize::Scale(Some(image::imageops::FilterType::CatmullRom))
    } else {
        Resize::Scale(None)
    };
    let area = Rect::new(0, 0, target_width_cols, u16::MAX);
    let rect = protocol.size_for(resize, area);
    (rect.width.max(1), rect.height.max(1))
}

fn clean_selected_line(
    line: &crate::document::RenderedLine,
    links: &[&crate::document::LinkRef],
) -> Option<String> {
    use crate::document::LineType;

    let content = line.content();
    if *line.line_type() == LineType::CodeBlock {
        if content.starts_with('┌') || content.starts_with('└') {
            return None;
        }
        if let Some(stripped) = content.strip_prefix("│ ") {
            let stripped = stripped.strip_suffix(" │").unwrap_or(stripped);
            return Some(stripped.trim_end_matches(' ').to_string());
        }
        return Some(content.to_string());
    }
    if let Some(spans) = line.spans() {
        let mut out = String::new();
        let mut in_link = false;
        let mut link_idx = 0usize;
        for span in spans {
            if span.style().link {
                if !in_link {
                    if let Some(link) = links.get(link_idx) {
                        out.push_str(&link.url);
                    } else {
                        out.push_str(span.text());
                    }
                    link_idx += 1;
                    in_link = true;
                }
            } else {
                in_link = false;
                out.push_str(span.text());
            }
        }
        return Some(out);
    }
    Some(content.to_string())
}

pub(super) fn is_markdown_ext(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
    })
}

// Implement Default for Model to allow std::mem::take
impl Default for Model {
    fn default() -> Self {
        Self {
            document: Document::empty(),
            viewport: Viewport::new(80, 24, 0),
            file_path: PathBuf::new(),
            link_history: Vec::new(),
            html_source: false,
            preview_offset: 0,
            reader_root: None,
            source_dir: None,
            base_dir: PathBuf::from("."),
            toc_visible: false,
            toc_selected: None,
            toc_scroll_offset: 0,
            watch_enabled: false,
            mouse_enabled: true,
            config_global_path: None,
            config_local_path: None,
            help_visible: false,
            help_scroll_offset: 0,
            hovered_link_url: None,
            link_picker_items: Vec::new(),
            toast: None,
            search_query: None,
            search_matches: Vec::new(),
            search_match_index: None,
            search_allow_short: false,
            should_quit: false,
            toc_focused: false,
            image_protocols: HashMap::new(),
            original_images: HashMap::new(),
            picker: None,
            last_image_scale_height: 0,
            last_image_scale_width: 80,
            image_layout_heights: HashMap::new(),
            progressive: super::progressive::Progressive::default(),
            resize_pending: false,
            image_scroll_cooldown_ticks: 0,
            image_mode: None,
            selection: None,
            selection_columns: None,
            images_enabled: true,
            wrap_width: None,
            browse_mode: false,
            browse_dir: PathBuf::from("."),
            browse_entries: Vec::new(),
            editor_mode: false,
            editor_buffer: None,
            editor_scroll_offset: 0,
            editor_disk_hash: None,
            editor_disk_conflict: false,
            save_confirmed: false,
            quit_confirmed: false,
            exit_confirmed: false,
            external_editor: None,
            needs_full_redraw: false,
            failed_mermaid_srcs: HashSet::new(),
            failed_math_srcs: HashSet::new(),
            no_inline_math: false,
        }
    }
}
