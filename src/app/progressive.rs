//! Reserve the complete reading layout, but retain pixels only around the viewport.
use super::Model;
use super::figure::figure_size;
use crate::document::article::ImageAssets;
use ratatui_image::{Resize, ResizeEncodeRender, picker::Picker, protocol::StatefulProtocol};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, Weak, mpsc};

struct Decode {
    article: Arc<ImageAssets>,
    src: String,
    pixels: (u32, u32),
    picker: Picker,
    area: ratatui::layout::Rect,
    reply: mpsc::Sender<Option<Box<StatefulProtocol>>>,
}

// A rendezvous channel keeps a single decoder across document reloads. The UI
// never waits for it or queues speculative work behind a slow image.
fn decoder() -> &'static mpsc::SyncSender<Decode> {
    static WORKER: OnceLock<mpsc::SyncSender<Decode>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<Decode>(0);
        let _ = std::thread::Builder::new()
            .name("article-images".into())
            .spawn(move || {
                for job in receiver {
                    let (width, height) = job.pixels;
                    let scaled = std::panic::catch_unwind(|| {
                        let image = job.article.decode(&job.src)?;
                        let image =
                            image.resize(width, height, image::imageops::FilterType::Triangle);
                        let mut protocol = job.picker.new_resize_protocol(image);
                        // Kitty encoding compresses and encodes the whole image. Finish it
                        // here, before the UI receives the protocol for its first draw.
                        if job.picker.protocol_type() == ratatui_image::picker::ProtocolType::Kitty
                        {
                            let resize = Resize::Scale(None);
                            if let Some(rect) = protocol.needs_resize(&resize, job.area) {
                                protocol.resize_encode(&resize, rect);
                                protocol.last_encoding_result()?.ok()?;
                            }
                        }
                        Some(Box::new(protocol))
                    });
                    let _ = job.reply.send(scaled.ok().flatten());
                }
            });
        sender
    })
}

struct InFlight {
    src: String,
    pixels: (u32, u32),
    state: DecodeState,
}

enum DecodeState {
    Waiting(mpsc::Receiver<Option<Box<StatefulProtocol>>>),
    Ready(Option<Box<StatefulProtocol>>),
}

#[derive(Default)]
pub(super) struct Progressive {
    pub pending: bool,
    article: Weak<ImageAssets>,
    pub(super) markdown: Option<Arc<ImageAssets>>,
    checked_markdown: bool,
    flight: Option<InFlight>,
    last_view: Option<(usize, u16, u16)>,
    failed: HashSet<String>,
}

impl Progressive {
    pub(super) fn waiting(&mut self) -> bool {
        let Some(job) = &mut self.flight else {
            return false;
        };
        if let DecodeState::Waiting(receiver) = &job.state {
            job.state = match receiver.try_recv() {
                Ok(image) => DecodeState::Ready(image),
                Err(mpsc::TryRecvError::Disconnected) => DecodeState::Ready(None),
                Err(mpsc::TryRecvError::Empty) => return true,
            };
        }
        false
    }
}

impl Model {
    // Rex can start a split with temporary cell metrics. Once the client
    // attaches, the PTY's pixel dimensions supersede the startup probe.
    pub(super) fn sync_reader_cells(&mut self) {
        if !crate::reader_mode() || self.document.images().is_empty() {
            return;
        }
        let Ok(size) = crossterm::terminal::window_size() else {
            return;
        };
        if size.columns != self.viewport.width() || size.columns == 0 || size.rows == 0 {
            return;
        }
        let font = (size.width / size.columns, size.height / size.rows);
        if font.0 == 0 || font.1 == 0 {
            return;
        }
        let Some(picker) = &mut self.picker else {
            return;
        };
        if picker.font_size() == font
            || picker.protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks
        {
            return;
        }
        crate::perf::log_event(
            "reader.cell_size",
            format!("old={:?} new={font:?}", picker.font_size()),
        );
        // ratatui-image has no font-size setter. Reuse the detected protocol
        // without sending a second capability query during interactive input.
        #[allow(deprecated)]
        let mut adjusted = ratatui_image::picker::Picker::from_fontsize(font);
        adjusted.set_protocol_type(picker.protocol_type());
        *picker = adjusted;
        self.image_protocols.clear();
        self.original_images.clear();
        self.progressive.last_view = None;
        self.progressive.flight = None;
        if self.document.article.is_some() || self.progressive.markdown.is_some() {
            self.reflow_layout();
        }
    }

    pub(super) fn article_heights(&self, article: &ImageAssets) -> HashMap<String, usize> {
        let Some(picker) = self.picker.as_ref().filter(|_| self.images_enabled) else {
            return HashMap::new();
        };
        let mut heights = HashMap::new();
        let mut budget = 100_000;
        let width = self.layout_width();
        for (key, size) in article.sizes() {
            if std::ptr::eq(self.progressive.article.as_ptr(), article)
                && self.progressive.failed.contains(key)
            {
                continue;
            }
            let (_, rows) = figure_size(size, picker.font_size(), width, self.viewport.height());
            let rows = usize::from(rows);
            if rows > budget {
                break;
            }
            budget -= rows;
            heights.insert(key.clone(), rows);
        }
        heights
    }

    fn fail_article_image(&mut self, src: String) {
        self.progressive.failed.insert(src);
        self.progressive.pending = true;
        self.reflow_layout();
        self.show_toast(super::ToastLevel::Warning, "图片加载失败，已保留图注");
    }

    pub(super) fn use_progressive_images(&mut self) -> bool {
        if self.document.article.is_some() {
            return true;
        }
        if !crate::reader_mode() || self.document.images().is_empty() {
            return false;
        }
        if !self.progressive.checked_markdown
            && self
                .picker
                .as_ref()
                .is_some_and(|p| p.protocol_type() == ratatui_image::picker::ProtocolType::Kitty)
        {
            self.progressive.checked_markdown = true;
            if let Some(images) = ImageAssets::from_markdown(&self.document, &self.base_dir) {
                self.progressive.article = Arc::downgrade(&images);
                self.progressive.markdown = Some(images);
                self.image_protocols.clear();
                self.reflow_layout();
            }
        }
        self.progressive.markdown.is_some()
    }

    pub(super) fn load_article_images(&mut self) {
        let Some(article) = self
            .document
            .article
            .as_ref()
            .map(|doc| doc.images.clone())
            .or_else(|| self.progressive.markdown.clone())
        else {
            return;
        };
        let Some(picker) = &self.picker else { return };
        let showing_source = self.document.article.is_some() && self.html_source;
        if !self.progressive.article.ptr_eq(&Arc::downgrade(&article)) || showing_source {
            self.progressive = Progressive {
                article: Arc::downgrade(&article),
                ..Progressive::default()
            };
            self.image_protocols.clear();
        }
        if showing_source {
            return;
        }
        let start = self.viewport.offset();
        let height = self.viewport.height();
        let width = self.layout_width();
        let end = start + usize::from(height);
        let margin = usize::from(height) / 2;
        let previous = self.progressive.last_view.replace((start, width, height));
        if previous.is_none_or(|(_, w, h)| w != width || h != height) {
            self.image_protocols.clear();
        }
        let mut nearby: Vec<_> = self
            .document
            .images()
            .iter()
            .filter(|image| {
                image.line_range.end > start.saturating_sub(margin)
                    && image.line_range.start < end + margin
            })
            .collect();
        nearby.sort_by_key(|image| image.line_range.end <= start || image.line_range.start >= end);
        let keep: HashSet<_> = nearby.iter().map(|i| i.src.as_str()).collect();
        self.image_protocols
            .retain(|src, _| keep.contains(src.as_str()));
        let cell = picker.font_size();
        let bounds = |src: &str, rows: u16| {
            let size = article.dimensions(src).unwrap_or((1, 1));
            let (cols, _) = figure_size(size, cell, width, height);
            (
                cols,
                (
                    (u32::from(cols) * u32::from(cell.0)).min(size.0),
                    (u32::from(rows) * u32::from(cell.1)).min(size.1),
                ),
            )
        };
        if self.progressive.waiting() {
            self.progressive.pending = true;
            return;
        }
        if let Some(job) = self.progressive.flight.take()
            && let Some(current) = nearby.iter().find(|i| i.src == job.src)
            && let Ok(rows) = u16::try_from(current.line_range.len())
            && job.pixels == bounds(&job.src, rows).1
        {
            if let DecodeState::Ready(Some(image)) = job.state {
                let (cols, _) = bounds(&job.src, rows);
                let protocol = *image;
                crate::perf::log_event(
                    "article.image",
                    format!(
                        "src={} rows={rows} viewport={start}..{end}",
                        if job.src.starts_with("data:") {
                            "embedded"
                        } else {
                            &job.src
                        }
                    ),
                );
                self.image_protocols.insert(job.src, (protocol, cols, rows));
            } else {
                self.fail_article_image(job.src);
                return;
            }
        }

        let Some(next) = nearby.into_iter().find(|image| {
            article.dimensions(&image.src).is_some()
                && !self.progressive.failed.contains(&image.src)
                && !self.image_protocols.contains_key(&image.src)
        }) else {
            return;
        };
        self.progressive.pending = true;
        // Let navigation settle before dispatching the newest visible image.
        if previous != self.progressive.last_view {
            return;
        }
        let rows = u16::try_from(next.line_range.len()).unwrap_or(0);
        let (cols, target) = bounds(&next.src, rows);
        let (reply, receiver) = mpsc::channel();
        let request = Decode {
            article: Arc::clone(&article),
            src: next.src.clone(),
            pixels: target,
            picker: picker.clone(),
            area: ratatui::layout::Rect::new(0, 0, cols, rows),
            reply,
        };
        if target.0 == 0 || target.1 == 0 || u64::from(target.0) * u64::from(target.1) > 4_000_000 {
            self.fail_article_image(request.src);
            return;
        }
        match decoder().try_send(request) {
            Ok(()) => {
                self.progressive.flight = Some(InFlight {
                    src: next.src.clone(),
                    pixels: target,
                    state: DecodeState::Waiting(receiver),
                });
            }
            Err(mpsc::TrySendError::Full(_)) => {}
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.fail_article_image(next.src.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::article::Article;
    use base64::Engine;
    use ratatui_image::picker::ProtocolType;

    fn poll_until(model: &mut Model, done: impl Fn(&Model) -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !done(model) {
            assert!(
                std::time::Instant::now() < deadline,
                "image worker timed out"
            );
            std::thread::yield_now();
            model.load_nearby_images();
        }
    }

    #[test]
    fn failed_decode_releases_reserved_rows_without_losing_the_caption() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("figure.png");
        image::RgbaImage::new(400, 400).save(&file).unwrap();
        let path = dir.path().join("page.html");
        let source = crate::html::fence(
            "<main><img src='figure.png' alt='Caption'><p>Next paragraph</p></main>",
        );
        let article = Article::parse(&path, &source).unwrap();
        let doc = article.layout(80, 80, &HashMap::new());
        let mut model = Model::new(path, doc, (86, 42)).with_picker(Some(Picker::halfblocks()));
        model.reflow_layout();
        assert!(model.document.images()[0].line_range.len() > 1);
        std::fs::remove_file(file).unwrap();
        model.load_nearby_images();
        poll_until(&mut model, |m| !m.progressive.pending);
        let image = &model.document.images()[0];
        assert_eq!(image.line_range.len(), 1);
        assert_eq!(
            model
                .document
                .line_at(image.line_range.end)
                .unwrap()
                .content(),
            "Caption"
        );
        assert!(crate::search::find_matches(&model.document, "加载图片").is_empty());
        assert_eq!(
            crate::search::find_matches(&model.document, "Next paragraph").len(),
            1
        );
    }

    #[test]
    fn hundred_images_keep_layout_and_jump_without_loading_intervening_pixels() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(960, 480)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
        let source = format!(
            "<html><main>{}</main></html>",
            format!("<img src='data:image/png;base64,{data}' alt='photo'>").repeat(100)
        );
        let path = std::path::PathBuf::from("index.html");
        let article = Article::parse(&path, &source).unwrap();
        let doc = article.layout(80, 80, &HashMap::new());
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Kitty);
        let mut model = Model::new(path, doc, (86, 42)).with_picker(Some(picker));
        model.toc_visible = false;
        model.reflow_layout();
        let lines = model.document.line_count();
        assert!(lines >= 1600);
        model.load_nearby_images();
        assert!(model.progressive.pending && model.image_protocols.is_empty());
        poll_until(&mut model, |m| m.progressive.flight.is_some());
        assert!(model.image_protocols.is_empty());
        // Reloading can reuse both the image keys and pixel dimensions.
        let replacement = Article::parse(&model.file_path, &source).unwrap();
        model.document.article = Some(replacement);
        model.reflow_layout();
        model.load_nearby_images();
        assert!(model.progressive.flight.is_none() && model.image_protocols.is_empty());
        poll_until(&mut model, |m| m.progressive.flight.is_some());
        model.viewport.go_to_bottom();
        poll_until(&mut model, |m| !m.progressive.pending);
        assert!(!model.progressive.pending);
        assert!(model.image_protocols.contains_key("article://99"));
        assert!(!model.image_protocols.contains_key("article://0"));
        assert!(model.image_protocols.len() <= 5);
        assert!(model.original_images.is_empty());
        assert_eq!(model.document.line_count(), lines);
        model.viewport.go_to_top();
        model.load_nearby_images();
        poll_until(&mut model, |m| m.progressive.flight.is_some());
        model.viewport.resize(46, 41);
        model.reflow_layout();
        model.load_nearby_images();
        poll_until(&mut model, |m| !m.progressive.pending);
        assert_eq!(model.image_protocols["article://0"].1, 40);
        assert!(model.document.line_count() < lines);
    }
}
