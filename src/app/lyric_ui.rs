mod inspector;
#[cfg(video_export)]
pub(super) use inspector::{offset_controls, plain_pager};
mod stage;
use super::{DialogWake, PlayerApp, egui};
use crate::i18n::{Text, tr};
use crate::lyrics::{
    Assets, Link, Loader, Mode,
    layout::{Frame, Pose},
    milliseconds,
};
use crate::ui_kit::{self, BadgeTone};
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};

struct Picker {
    track: Option<PathBuf>,
    future: Pin<Box<dyn Future<Output = Option<rfd::FileHandle>>>>,
}

/// The cover on screen and the copies of it drawn so far.
struct Shown {
    /// Only the picture and its key. A waiting stage must never display the
    /// previous track's lyrics, title or artist.
    album: Arc<Assets>,
    copies: Vec<(usize, egui::TextureHandle)>,
}

#[derive(Default)]
pub(super) struct PlayerLyrics {
    pub open: bool,
    tab: inspector::Tab,
    pub drop_zone: Option<egui::Rect>,
    pending_link: Option<PathBuf>,
    notice: Option<(f64, BadgeTone, Text)>,
    pub load: Loader,
    picker: Option<Picker>,
    pub page: usize,
    scroll: f32,
    browse: Option<stage::Browse>,
    shown: Option<Shown>,
    zoom: bool,
    /// Freeze the clicked copy's bounds for the entire zoom, including close.
    origin: Option<[egui::Pos2; 4]>,
    dock: Option<egui::Rect>,
    projected_cover: Option<[egui::Pos2; 4]>,
    motion: crate::lyrics::motion::Motion,
}

impl PlayerLyrics {
    fn notify(
        &mut self,
        ctx: &egui::Context,
        tone: BadgeTone,
        text: impl Fn() -> String + 'static,
    ) {
        self.notice = Some((ctx.input(|i| i.time) + 2.6, tone, text.into()));
        ctx.request_repaint();
    }

    fn active_notice(&mut self, ctx: &egui::Context) -> Option<(BadgeTone, String)> {
        let (until, tone, text) = self.notice.as_ref()?;
        let remaining = until - ctx.input(|i| i.time);
        if remaining <= 0. {
            self.notice = None;
            return None;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        Some((*tone, text.get()))
    }

    pub(super) fn draw_notice(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        if self.open {
            return;
        }
        let Some((tone, text)) = self.active_notice(ui.ctx()) else {
            return;
        };
        let mut area = canvas;
        area.min.y += 32.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui_kit::badge(ui, &text, tone);
        });
    }
}

impl PlayerApp {
    pub(super) fn sync_lyrics(&mut self, ctx: &egui::Context) {
        MOTION_QUERY.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("motion-preference".into())
                .spawn(|| {
                    let _ = REDUCED.set(crate::lyrics::motion::system_reduced());
                });
        });
        if self.lyrics.load.get().is_none() {
            self.release_cover();
            // A click on a thumbnail can open the dialog during this load.
            // Starting a different request below still closes it.
            if !self.lyrics.load.pending() {
                self.lyrics.zoom = false;
            }
            self.lyrics.follow_playback();
        }
        let prefs = &mut self.preferences.lyrics;
        let state = &mut self.lyrics;
        if let Some(picker) = state.picker.as_mut() {
            let waker = Waker::from(Arc::new(DialogWake(ctx.clone())));
            if let Poll::Ready(answer) = picker
                .future
                .as_mut()
                .poll(&mut Context::from_waker(&waker))
            {
                if let Some(file) = answer {
                    if let Some(song) = picker.track.take() {
                        state.pending_link = Some(song.clone());
                        prefs.set_file(song, file.path().to_owned());
                    } else {
                        file.path().clone_into(&mut prefs.folder);
                    }
                    state.load = Loader::default();
                }
                state.picker = None;
            }
        }
        let Some(path) = self
            .cursor
            .as_ref()
            .filter(|_| !self.demo)
            .map(|c| c.entry.source.path())
        else {
            state.pending_link = None;
            if state.load.request.is_some() {
                state.load = Loader::default();
                state.follow_playback();
            }
            return;
        };
        let id = self.decoder.request_id();
        if state.load.request == Some(id) && state.load.path == path {
            // A picker may complete after the user switched songs. Announce
            // only the active track's result, once the worker has published it.
            if let Some(assets) = state.load.get()
                && state.pending_link.take().as_deref() == Some(path)
            {
                if assets.manual_failed || assets.lyrics.is_none() {
                    state.notify(ctx, BadgeTone::Warning, tr::lyrics_link_fallback);
                } else {
                    state.notify(ctx, BadgeTone::Success, tr::lyrics_linked);
                }
            }
            return;
        }
        let manual = prefs.link(path).map(|l| l.file.clone()).unwrap_or_default();
        let folder = prefs.folder.clone();
        if let Some(media) = self.playback_media() {
            self.release_cover();
            self.lyrics.zoom = false;
            self.lyrics.page = 0;
            self.lyrics.follow_playback();
            self.lyrics.projected_cover = None;
            self.lyrics.motion = crate::lyrics::motion::Motion::default();
            self.lyrics
                .load
                .start(id, media, manual, folder, ctx.clone());
        }
    }
    pub(super) fn seek_to_frame(&mut self, target: u64, rate: u32) {
        self.resume = None;
        self.output.pause();
        match self.decoder.seek(target) {
            Ok(()) => {
                self.lyrics.follow_playback();
                self.playback_restore_pending = true;
                let time = super::format_timestamp(target, rate);
                self.status = super::StatusLine::idle(move || tr::status_seeking_to(time.as_str()));
            }
            Err(e) => {
                self.playback_restore_pending = false;
                if self.playback_intent {
                    self.output.play();
                }
                self.status = super::StatusLine::warning(e);
            }
        }
    }
    pub(super) fn lyric_offset(&self) -> i32 {
        self.preferences
            .lyrics
            .link(&self.lyrics.load.path)
            .map_or(0, |l| l.offset)
    }
    fn set_lyric_offset(&mut self, offset: i32) {
        let song = &self.lyrics.load.path;
        if song.as_os_str().is_empty() || offset == self.lyric_offset() {
            return;
        }
        let prefs = &mut self.preferences.lyrics;
        let file = prefs.link(song).map(|l| l.file.clone()).unwrap_or_default();
        prefs.update(Link {
            song: song.clone(),
            file,
            offset,
        });
    }
    fn lyric_media_ms(&self) -> Option<i64> {
        let metrics = self.decoder.snapshot().metrics()?;
        let sample = if self
            .output
            .is_configured_for_playback(self.decoder.request_id(), self.decoder.playback_epoch())
        {
            self.output.snapshot().playhead_frames()
        } else {
            metrics.target_frame()
        };
        Some(milliseconds(sample, metrics.sample_rate()))
    }
    pub(super) fn display_mode(&self) -> Mode {
        self.preferences
            .lyrics
            .style
            .for_assets(self.display_assets().map(Arc::as_ref))
            .mode
    }
    fn current_assets(&self) -> Option<&Arc<Assets>> {
        if self.demo
            || self.lyrics.load.request != Some(self.decoder.request_id())
            || self.cursor.as_ref()?.entry.source.path() != self.lyrics.load.path
        {
            return None;
        }
        self.lyrics.load.get()
    }
    /// The temporary picture belongs to the player only. The inspector and
    /// export continue to follow the actual request and its completion.
    fn display_assets(&self) -> Option<&Arc<Assets>> {
        self.current_assets().or_else(|| self.shared_album())
    }
    pub(super) fn playback_lyrics(&mut self, ctx: &egui::Context, aspect: f32) -> Option<Frame> {
        // The inspector can displace the sidebar, leaving the scene as the
        // only place that has seen the current picture.
        self.sync_cover();
        let assets = self.display_assets()?.clone();
        let mut style = self.preferences.lyrics.style.for_assets(Some(&assets));
        self.lyrics.expire_browse(ctx, style.mode);
        let duration = self.motion_duration(ctx);
        if reduced(ctx) {
            style.effect = crate::lyrics::Effect::Cut;
            style.lift = crate::lyrics::Lift::Off;
            style.scroll = false;
        }
        let (pose, moving) =
            self.lyrics
                .motion
                .follow(Pose::of(style), std::time::Instant::now(), duration);
        if moving {
            ctx.request_repaint();
        }
        if pose.shown <= 0. {
            return None;
        }
        let ms = if let Some(doc) = &assets.lyrics {
            doc.clock(self.lyric_media_ms()?, self.lyric_offset())
        } else {
            0
        };
        let mut frame = Frame::new(assets, style, pose, ms, self.lyrics.page, aspect);
        if let Some(browse) = self.lyrics.browse {
            frame.browse = Some(browse.line);
            frame.arrange(self.lyrics.page);
        }
        Some(frame)
    }

    fn cover_key(&self) -> Option<String> {
        self.playing_info()?.1.cover.clone()
    }

    fn shared_album(&self) -> Option<&Arc<Assets>> {
        let album = &self.lyrics.shown.as_ref()?.album;
        (album.art_key.as_deref()? == self.cover_key()?).then_some(album)
    }

    /// Drop the last track's cover unless this one has the same: an album then
    /// keeps it on screen while the next file is read.
    fn release_cover(&mut self) {
        if self.shared_album().is_none() {
            self.lyrics.shown = None;
        }
    }

    /// The track's own cover, or until its file is read the same one from the
    /// last track.
    fn sync_cover(&mut self) {
        if let Some(assets) = self.current_assets() {
            let previous = self
                .lyrics
                .shown
                .as_ref()
                .and_then(|s| s.album.art.as_ref());
            if let (Some(old), Some(new)) = (previous, &assets.art)
                && Arc::ptr_eq(old, new)
            {
                return;
            }
            self.lyrics.shown = assets.art.as_ref().map(|art| Shown {
                album: Arc::new(Assets {
                    art: Some(art.clone()),
                    art_key: assets.art_key.clone(),
                    ..Default::default()
                }),
                copies: Vec::new(),
            });
        } else {
            self.release_cover();
        }
    }

    /// The proportions of the cover. The library's thumbnails are square, and
    /// so is an empty window.
    pub(super) fn cover_size(&mut self) -> egui::Vec2 {
        self.sync_cover();
        #[allow(
            clippy::cast_precision_loss,
            reason = "cover edges are at most 2048 px"
        )]
        self.lyrics
            .shown
            .as_ref()
            .and_then(|s| s.album.art.as_ref())
            .map_or(egui::Vec2::splat(1.), |art| {
                art.size.map(|edge| edge as f32).into()
            })
    }

    /// The track's own cover to be drawn at `size`, in the smallest copy that
    /// is not enlarged by it.
    fn cover_texture(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
    ) -> Option<egui::TextureHandle> {
        self.sync_cover();
        let shown = self.lyrics.shown.as_mut()?;
        let art = shown.album.art.as_ref()?;
        let wanted = size * ctx.pixels_per_point();
        #[allow(
            clippy::cast_precision_loss,
            reason = "cover edges are at most 2048 px"
        )]
        let level = art
            .levels()
            .take_while(|([width, height], _)| {
                *width as f32 >= wanted.x && *height as f32 >= wanted.y
            })
            .count()
            .saturating_sub(1);
        if let Some((_, copy)) = shown.copies.iter().find(|(drawn, _)| *drawn == level) {
            return Some(copy.clone());
        }
        let (size, rgba) = art.levels().nth(level)?;
        let image = egui::ColorImage::from_rgba_unmultiplied(size.map(|n| n as usize), rgba);
        let copy = ctx.load_texture("Album cover", image, egui::TextureOptions::LINEAR);
        shown.copies.push((level, copy.clone()));
        Some(copy)
    }

    fn cover_or_thumbnail(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
    ) -> Option<egui::TextureHandle> {
        self.cover_texture(ctx, size).or_else(|| {
            let key = self.cover_key()?;
            let edge = size.max_elem() * ctx.pixels_per_point();
            let sizes = crate::library::COVER_SIZES;
            #[allow(clippy::cast_precision_loss, reason = "thumbnail edges")]
            let thumbnail = sizes.iter().find(|size| **size as f32 >= edge);
            self.covers
                .get_or_cached(ctx, &key, *thumbnail.unwrap_or(&sizes[2]))
        })
    }

    /// The cover to draw at `size` outside the scene.
    pub(super) fn docked_cover(
        &mut self,
        ctx: &egui::Context,
        size: egui::Vec2,
    ) -> Option<egui::TextureHandle> {
        if !self.preferences.lyrics.style.cover {
            return None;
        }
        self.cover_or_thumbnail(ctx, size)
    }

    pub(super) fn cover_zoom_button(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        // Keep narrow prints clickable. The animation still starts at the picture.
        let hit =
            egui::Rect::from_center_size(rect.center(), rect.size().max(egui::Vec2::splat(24.)));
        if ui
            .interact(hit, ui.id().with("docked-cover"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::ZoomIn)
            .clicked()
        {
            self.lyrics.origin = Some(corners(rect));
            self.lyrics.zoom = true;
        }
    }

    /// Where the picture sits outside the stage: lyrics that show the cover
    /// on the stage fly it from here.
    pub(super) fn set_cover_dock(&mut self, rect: Option<egui::Rect>) {
        self.lyrics.dock = rect;
    }
    pub(super) fn cover_dialog(&mut self, ctx: &egui::Context) {
        if !self.preferences.lyrics.style.cover {
            self.lyrics.zoom = false;
            return;
        }
        let amount = ctx.animate_bool_with_time(
            egui::Id::new("cover-expansion"),
            self.lyrics.zoom,
            f32::from(self.motion_duration(ctx)) * 0.00052,
        );
        if !self.lyrics.zoom && amount <= 0. {
            return;
        }
        let size = self.cover_size();
        let bounds = ctx.content_rect().size() * 0.77;
        let size = size * (bounds.x / size.x).min(bounds.y / size.y);
        let Some(texture) = self.cover_or_thumbnail(ctx, size) else {
            self.lyrics.zoom = false;
            return;
        };
        let r = egui::Modal::new(egui::Id::new("album-zoom"))
            .frame(egui::Frame::NONE)
            .backdrop_color(egui::Color32::from_black_alpha(220).gamma_multiply(amount))
            .show(ctx, |ui| {
                let (rect, click) = ui.allocate_exact_size(size, egui::Sense::click());
                let end = corners(rect);
                cover_quad(
                    &ui.painter().with_clip_rect(ctx.content_rect()),
                    texture.id(),
                    self.lyrics.origin.unwrap_or(end),
                    end,
                    amount,
                );
                click.clicked()
            });
        if r.inner || r.should_close() {
            self.lyrics.zoom = false;
        }
    }
}

static MOTION_QUERY: std::sync::Once = std::sync::Once::new();
static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
fn reduced(ctx: &egui::Context) -> bool {
    ctx.global_style().animation_time <= 0. || REDUCED.get().copied().unwrap_or(false)
}
/// Clockwise from the top left.
pub(super) fn corners(r: egui::Rect) -> [egui::Pos2; 4] {
    [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
}
fn cover_quad(
    painter: &egui::Painter,
    texture: egui::TextureId,
    from: [egui::Pos2; 4],
    to: [egui::Pos2; 4],
    t: f32,
) {
    let mut mesh = egui::Mesh::with_texture(texture);
    for (i, uv) in corners(egui::Rect::from_min_max(
        egui::Pos2::ZERO,
        egui::pos2(1., 1.),
    ))
    .into_iter()
    .enumerate()
    {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: from[i] + (to[i] - from[i]) * t,
            uv,
            color: egui::Color32::WHITE,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(mesh);
}
impl PlayerApp {
    fn motion_duration(&self, ctx: &egui::Context) -> u16 {
        if reduced(ctx) {
            0
        } else {
            self.preferences.lyrics.switch_ms.min(2480)
        }
    }
    pub(super) fn move_cover(&mut self, ctx: &egui::Context, stage: egui::Rect, frame: &mut Frame) {
        let amount = frame.cover_amount();
        self.lyrics.projected_cover = None;
        if !frame.visible {
            return;
        }
        let Some(cover) = frame.cover else {
            return;
        };
        let to = corners(cover).map(|c| {
            let [x, y, _, w] = frame.cover_plane().map(c);
            stage.min + egui::vec2(x / w + 1., 1. - y / w) * stage.size() * 0.5
        });
        self.lyrics.projected_cover = Some(to);
        if amount < 1.
            && let Some(r) = self.lyrics.dock
            && let Some(tex) =
                self.cover_texture(ctx, r.size().max(egui::Rect::from_points(&to).size()))
        {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("moving-art"),
            ));
            cover_quad(&painter, tex.id(), corners(r), to, amount);
            frame.cover = None;
        }
    }
}

fn lyric_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["lrc", "lrcx", "txt"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

impl PlayerApp {
    pub(super) fn lyric_drop_zone(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if ui.rect_contains_pointer(rect) {
            self.lyrics.drop_zone = Some(rect);
        }
    }

    pub(super) fn handle_lyric_drop(&mut self, ctx: &egui::Context, paths: &mut Vec<PathBuf>) {
        if !paths.iter().any(|path| lyric_file(path)) {
            return;
        }
        if paths.len() != 1 {
            paths.retain(|path| !lyric_file(path));
            self.lyrics
                .notify(ctx, BadgeTone::Warning, tr::lyrics_drop_one);
        } else if let Some(song) = self.cursor.as_ref().filter(|_| !self.demo)
            && (self.lyrics.drop_zone.is_some() || ctx.pointer_hover_pos().is_none())
        {
            self.lyrics.pending_link = Some(song.entry.source.path().to_owned());
            self.preferences
                .lyrics
                .set_file(song.entry.source.path().to_owned(), paths.remove(0));
            self.lyrics.load = Loader::default();
            self.lyrics
                .notify(ctx, BadgeTone::Neutral, tr::lyrics_loading_linked);
        } else {
            paths.clear();
            self.lyrics
                .notify(ctx, BadgeTone::Warning, tr::lyrics_drop_needs_track);
        }
    }

    pub(super) fn drop_overlay(&self, ctx: &egui::Context) {
        let area = ctx.content_rect().shrink(24.);
        let lyric = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .any(|f| f.path.as_deref().is_some_and(lyric_file))
        });
        let (rect, message) = if !lyric {
            (area, tr::lyrics_drop_media())
        } else if self.demo || self.cursor.is_none() {
            (area, tr::lyrics_open_track())
        } else if ctx.input(|i| i.raw.hovered_files.len() != 1) {
            (area, tr::lyrics_drop_single())
        } else if let Some(zone) = self.lyrics.drop_zone {
            (zone, tr::lyrics_drop_link())
        } else {
            (area, tr::lyrics_drop_on_stage())
        };
        super::draw_drop_overlay(ctx, rect, &message);
    }
}
