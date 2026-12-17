mod inspector;
#[cfg(video_export)]
pub(super) use inspector::{offset_controls, plain_pager};
mod stage;
use super::{DialogWake, PlayerApp, egui};
use crate::lyrics::{Link, Loader};
use crate::lyrics::{
    Mode, TrackArtwork,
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

#[derive(Default)]
pub(super) struct PlayerLyrics {
    pub open: bool,
    pub drop_zone: Option<egui::Rect>,
    pending_link: Option<PathBuf>,
    notice: Option<(f64, BadgeTone, String)>,
    pub load: Loader,
    picker: Option<Picker>,
    pub page: usize,
    scroll: f32,
    browse: Option<stage::Browse>,
    art: Option<(Arc<TrackArtwork>, egui::TextureHandle)>,
    zoom: bool,
    origin: Option<[egui::Pos2; 4]>,
    dock: Option<egui::Rect>,
    on_stage: bool,
    motion: crate::lyrics::motion::Motion,
}

impl PlayerLyrics {
    fn notify(&mut self, ctx: &egui::Context, tone: BadgeTone, text: impl Into<String>) {
        self.notice = Some((ctx.input(|i| i.time) + 2.6, tone, text.into()));
        ctx.request_repaint();
    }

    pub(super) fn draw_notice(&mut self, ui: &mut egui::Ui, canvas: egui::Rect) {
        let Some((until, tone, text)) = &self.notice else {
            return;
        };
        let remaining = until - ui.input(|i| i.time);
        if remaining <= 0. {
            self.notice = None;
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        let mut area = canvas;
        area.min.y += 32.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui_kit::badge(ui, text, *tone);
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
            self.lyrics.art = None;
            self.lyrics.zoom = false;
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
                    state.notify(
                        ctx,
                        BadgeTone::Warning,
                        "Link unavailable · Using automatic lookup",
                    );
                } else {
                    state.notify(ctx, BadgeTone::Success, "Lyrics linked to current track");
                }
            }
            return;
        }
        let manual = prefs.link(path).map(|l| l.file.clone()).unwrap_or_default();
        let folder = prefs.folder.clone();
        if let Some(media) = self.playback_media() {
            self.lyrics.art = None;
            self.lyrics.zoom = false;
            self.lyrics.page = 0;
            self.lyrics.follow_playback();
            self.lyrics.on_stage = false;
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
                self.status = super::StatusLine::idle(format!(
                    "Seeking to {}",
                    super::format_timestamp(target, rate)
                ));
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
    fn display_style(&self) -> crate::lyrics::Style {
        self.preferences
            .lyrics
            .style
            .for_assets(self.current_assets().map(Arc::as_ref))
    }
    pub(super) fn display_enabled(&self) -> bool {
        self.display_style().mode != Mode::Off
    }
    fn current_assets(&self) -> Option<&Arc<crate::lyrics::Assets>> {
        if self.demo
            || self.lyrics.load.request != Some(self.decoder.request_id())
            || self.cursor.as_ref()?.entry.source.path() != self.lyrics.load.path
        {
            return None;
        }
        self.lyrics.load.get()
    }
    pub(super) fn playback_lyrics(&mut self, ctx: &egui::Context, aspect: f32) -> Option<Frame> {
        let assets = self.current_assets()?.clone();
        let mut style = self.display_style();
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

    fn cover_texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let art = self.current_assets()?.art.clone()?;
        if self
            .lyrics
            .art
            .as_ref()
            .is_none_or(|(a, _)| !Arc::ptr_eq(a, &art))
        {
            let image =
                egui::ColorImage::from_rgba_unmultiplied(art.size.map(|n| n as usize), &art.rgba);
            self.lyrics.art = Some((
                art,
                ctx.load_texture("Album cover", image, egui::TextureOptions::LINEAR),
            ));
        }
        self.lyrics.art.as_ref().map(|(_, t)| t.clone())
    }
    pub(super) fn transport_art(&mut self, ui: &mut egui::Ui, pos: egui::Pos2, width: f32) {
        let style = self.display_style();
        self.lyrics.dock = None;
        if !style.cover {
            return;
        }
        let center = pos + egui::vec2(17., 16.);
        self.lyrics.dock = Some(egui::Rect::from_center_size(center, egui::Vec2::splat(32.)));
        if style.cover_on_stage() {
            return;
        }
        if std::mem::take(&mut self.lyrics.on_stage) && self.motion_duration(ui.ctx()) > 0 {
            ui.ctx().request_repaint();
            return;
        }
        let Some(texture) = self.cover_texture(ui.ctx()) else {
            return;
        };
        let size = texture.size_vec2();
        let r = egui::Rect::from_center_size(
            pos + egui::vec2(17., 16.),
            size * (32. / size.max_elem()),
        );
        self.lyrics.dock = Some(r);
        self.lyrics.origin = Some(corners(r));
        ui.painter().image(
            texture.id(),
            r,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        if ui
            .interact(r, ui.id().with("album"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::ZoomIn)
            .clicked()
        {
            self.lyrics.zoom = true;
        }
        if let Some(a) = self.current_assets() {
            let text =
                egui::Rect::from_min_size(pos + egui::vec2(40., 4.), egui::vec2(width - 41., 24.));
            ui.put(text, egui::Label::new(&a.title).truncate())
                .on_hover_text(format!("{}\n{}", a.title, a.artist));
        }
    }
    pub(super) fn cover_dialog(&mut self, ctx: &egui::Context) {
        let amount = ctx.animate_bool_with_time(
            egui::Id::new("cover-expansion"),
            self.lyrics.zoom,
            f32::from(self.motion_duration(ctx)) * 0.00052,
        );
        if !self.lyrics.zoom && amount <= 0. {
            return;
        }
        let Some(texture) = self.cover_texture(ctx) else {
            return;
        };
        let r = egui::Modal::new(egui::Id::new("album-zoom"))
            .frame(egui::Frame::NONE)
            .backdrop_color(egui::Color32::from_black_alpha(220).gamma_multiply(amount))
            .show(ctx, |ui| {
                let size = texture.size_vec2();
                let bounds = ctx.content_rect().size() * 0.77;
                let (rect, click) = ui.allocate_exact_size(
                    size * (bounds.x / size.x).min(bounds.y / size.y),
                    egui::Sense::click(),
                );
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
fn corners(r: egui::Rect) -> [egui::Pos2; 4] {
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
        self.lyrics.on_stage = amount > 0.;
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
        self.lyrics.origin = Some(to);
        if amount < 1.
            && let Some(r) = self.lyrics.dock
            && let Some(tex) = self.cover_texture(ctx)
        {
            let size = tex.size_vec2();
            let from = egui::Rect::from_center_size(r.center(), size * (32. / size.max_elem()));
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("moving-art"),
            ));
            cover_quad(&painter, tex.id(), corners(from), to, amount);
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
                .notify(ctx, BadgeTone::Warning, "Drop one lyrics file at a time");
        } else if let Some(song) = self.cursor.as_ref().filter(|_| !self.demo)
            && (self.lyrics.drop_zone.is_some() || ctx.pointer_hover_pos().is_none())
        {
            self.lyrics.pending_link = Some(song.entry.source.path().to_owned());
            self.preferences
                .lyrics
                .set_file(song.entry.source.path().to_owned(), paths.remove(0));
            self.lyrics.load = Loader::default();
            self.lyrics
                .notify(ctx, BadgeTone::Neutral, "Loading linked lyrics…");
        } else {
            paths.clear();
            self.lyrics.notify(
                ctx,
                BadgeTone::Warning,
                "Open a track and drop lyrics on the stage or source card",
            );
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
            (area, "Drop AC-4 / APAC / E-AC-3 media files")
        } else if self.demo || self.cursor.is_none() {
            (area, "Open a track to link lyrics")
        } else if ctx.input(|i| i.raw.hovered_files.len() != 1) {
            (area, "Drop a single lyrics file to link it")
        } else if let Some(zone) = self.lyrics.drop_zone {
            (zone, "Link lyrics to the current track")
        } else {
            (area, "Drop lyrics on the stage or source card")
        };
        super::draw_drop_overlay(ctx, rect, message);
    }
}
