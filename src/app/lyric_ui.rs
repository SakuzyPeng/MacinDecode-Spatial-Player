use super::{DialogWake, PlayerApp, egui};
use crate::lyrics::{Link, Loader};
use crate::lyrics::{
    Mode, TrackArtwork,
    layout::{Frame, Pose, Target},
    milliseconds,
};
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
    pub load: Loader,
    picker: Option<Picker>,
    pub page: usize,
    scroll: f32,
    art: Option<(Arc<TrackArtwork>, egui::TextureHandle)>,
    zoom: bool,
    origin: Option<[egui::Pos2; 4]>,
    dock: Option<egui::Rect>,
    on_stage: bool,
    motion: crate::lyrics::motion::Motion,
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
                        let offset = prefs.link(&song).map_or(0, |l| l.offset);
                        prefs.update(Link {
                            song,
                            file: file.path().to_owned(),
                            offset,
                        });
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
            if state.load.request.is_some() {
                state.load = Loader::default();
            }
            return;
        };
        let id = self.decoder.request_id();
        if state.load.request == Some(id) && state.load.path == path {
            return;
        }
        let manual = prefs.link(path).map(|l| l.file.clone()).unwrap_or_default();
        let folder = prefs.folder.clone();
        if let Some(media) = self.playback_media() {
            self.lyrics.art = None;
            self.lyrics.zoom = false;
            self.lyrics.page = 0;
            self.lyrics.scroll = 0.;
            self.lyrics.on_stage = false;
            self.lyrics.motion = crate::lyrics::motion::Motion::default();
            self.lyrics
                .load
                .start(id, media, manual, folder, ctx.clone());
        }
    }
    pub(super) fn lyrics_window(&mut self, ctx: &egui::Context) {
        let state = &mut self.lyrics;
        let prefs = &mut self.preferences.lyrics;
        egui::Window::new("Lyrics")
            .open(&mut state.open)
            .default_width(386.)
            .resizable(true)
            .vscroll(true)
            .show(ctx, |ui| {
                prefs.style.controls(ui, None);
                ui.horizontal_wrapped(|ui| {
                    ui.label("View transition");
                    ui.add(
                        egui::DragValue::new(&mut prefs.switch_ms)
                            .speed(10)
                            .range(0..=2480)
                            .suffix(" ms"),
                    );
                    if ui.button("Off").clicked() {
                        prefs.switch_ms = 0;
                    }
                    if ui.button("1×").clicked() {
                        prefs.switch_ms = 620;
                    }
                    if ui.button("½×").clicked() {
                        prefs.switch_ms = 1240;
                    }
                });
                ui.separator();
                ui.heading("Source");
                let path = &state.load.path;
                source_status(ui, &state.load);
                let mut reload = false;
                if !path.as_os_str().is_empty() {
                    let mut link = prefs.link(path).cloned().unwrap_or_else(|| Link {
                        song: path.clone(),
                        ..Link::default()
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Link lyrics…").clicked() {
                            state.picker = Some(Picker {
                                track: Some(path.clone()),
                                future: Box::pin(
                                    rfd::AsyncFileDialog::new()
                                        .add_filter("Lyrics", &["lrc", "lrcx", "txt"])
                                        .pick_file(),
                                ),
                            });
                        }
                        if !link.file.as_os_str().is_empty() && ui.button("Unlink").clicked() {
                            link.file.clear();
                            prefs.update(link.clone());
                            reload = true;
                        }
                        reload |= ui.button("Reload").clicked();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Offset");
                        if ui
                            .add(
                                egui::DragValue::new(&mut link.offset)
                                    .speed(10)
                                    .range(-600_000..=600_000)
                                    .suffix(" ms"),
                            )
                            .changed()
                        {
                            prefs.update(link);
                        }
                        ui.weak("Positive shows lyrics earlier");
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Lyrics folder…").clicked() {
                        state.picker = Some(Picker {
                            track: None,
                            future: Box::pin(rfd::AsyncFileDialog::new().pick_folder()),
                        });
                    }
                    if !prefs.folder.as_os_str().is_empty() && ui.button("Clear").clicked() {
                        prefs.folder.clear();
                        reload = true;
                    }
                });
                if !prefs.folder.as_os_str().is_empty() {
                    ui.label(prefs.folder.display().to_string());
                }
                if reload {
                    state.load = Loader::default();
                    ctx.request_repaint();
                }
            });
    }
}

impl PlayerApp {
    pub(super) fn seek_to_frame(&mut self, target: u64, rate: u32) {
        self.resume = None;
        self.output.pause();
        match self.decoder.seek(target) {
            Ok(()) => {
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
            let metrics = self.decoder.snapshot().metrics()?;
            let sample = if self.output.is_configured_for_playback(
                self.decoder.request_id(),
                self.decoder.playback_epoch(),
            ) {
                self.output.snapshot().playhead_frames()
            } else {
                metrics.target_frame()
            };
            doc.clock(
                milliseconds(sample, metrics.sample_rate()),
                self.lyric_offset(),
            )
        } else {
            0
        };
        Some(Frame::new(
            assets,
            style,
            pose,
            ms,
            self.lyrics.page,
            aspect,
        ))
    }
    pub(super) fn interact_lyrics(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        canvas: egui::Rect,
        frame: &Frame,
    ) {
        if !response.hovered() {
            return;
        }
        let doc = frame.assets.lyrics.as_ref();
        if let Some(doc) = doc
            && !doc.timed
            && (frame.style.mode == Mode::Page || ui.input(|i| i.modifiers.alt))
        {
            self.lyrics.scroll += ui.input(|i| i.smooth_scroll_delta.y);
            let scroll = self.lyrics.scroll;
            if scroll.abs() >= 28. {
                self.lyrics.scroll = 0.;
                self.lyrics.page = self
                    .lyrics
                    .page
                    .saturating_add_signed(if scroll > 0. { -1 } else { 1 })
                    .min(doc.lines.len() - 1);
            }
        }
        let Some(target) = ui
            .input(|i| i.pointer.hover_pos())
            .and_then(|pos| frame.hit(pos, canvas))
        else {
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !response.clicked() {
            return;
        }
        match (target, doc) {
            (Target::Cover, _) => self.lyrics.zoom = true,
            (Target::Line(_), None) => {}
            (Target::Line(i), Some(doc)) if !doc.timed => self.lyrics.page = i,
            (Target::Line(i), Some(doc)) => {
                if let Some(m) = self.decoder.snapshot().metrics() {
                    let start = doc.lines[i].start - doc.clock(0, self.lyric_offset());
                    let rate = m.sample_rate();
                    let sample = u64::try_from(start)
                        .unwrap_or(0)
                        .saturating_mul(u64::from(rate))
                        .div_ceil(1000);
                    if m.can_seek_to(sample) {
                        self.seek_to_frame(sample, rate);
                    }
                }
            }
        }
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
    pub(super) fn lyric_menu(&mut self, ui: &mut egui::Ui) {
        const MODES: [(Mode, &str); 5] = [
            (Mode::Off, "Off"),
            (Mode::Subtitles, "Subtitles"),
            (Mode::Screen, "Screen"),
            (Mode::Wall, "Lyrics Wall"),
            (Mode::Page, "Lyrics"),
        ];
        let assets = self.current_assets();
        let has_lyrics = assets.is_some_and(|a| a.lyrics.is_some());
        let album_only = !has_lyrics && assets.is_some_and(|a| a.art.is_some());
        let style = &mut self.preferences.lyrics.style;
        let name = if has_lyrics {
            MODES.iter().find(|(m, _)| *m == style.mode).unwrap().1
        } else if album_only && style.cover_on_stage() {
            "Album"
        } else {
            "Lyrics"
        };
        ui.menu_button(name, |ui| {
            for (mode, name) in MODES {
                if ui.selectable_value(&mut style.mode, mode, name).clicked() {
                    ui.close();
                }
            }
            if style.mode.physical() {
                ui.separator();
                for (value, name) in [(false, "In front wall"), (true, "Floating outside")] {
                    if ui
                        .selectable_value(&mut style.outside, value, name)
                        .clicked()
                    {
                        ui.close();
                    }
                }
            }
            if style.mode.physical() || style.mode == Mode::Subtitles {
                ui.separator();
                style.screen_options(ui, true);
            }
            if album_only && style.mode.full() {
                ui.checkbox(&mut style.cover, "Album cover");
            }
            if let Some(doc) = self
                .lyrics
                .load
                .get()
                .and_then(|a| a.lyrics.as_ref())
                .filter(|d| !d.timed)
            {
                ui.separator();
                ui.horizontal(|ui| {
                    let mut n = self.lyrics.page + 1;
                    ui.label("Line");
                    if ui
                        .add(egui::DragValue::new(&mut n).range(1..=doc.lines.len()))
                        .changed()
                    {
                        self.lyrics.page = n.saturating_sub(1);
                    }
                    ui.weak(format!("of {}", doc.lines.len()));
                });
                ui.weak(if style.mode == Mode::Page {
                    "Scroll to browse"
                } else {
                    "Alt + scroll to browse"
                });
            }
            ui.separator();
            if ui.button("Lyrics settings…").clicked() {
                self.lyrics.open = true;
                ui.close();
            }
        });
    }
}

fn source_status(ui: &mut egui::Ui, load: &Loader) {
    if let Some(assets) = load.get() {
        ui.label(&assets.title);
        let status = assets
            .lyrics
            .as_ref()
            .map_or("No lyrics found".to_owned(), |d| {
                let kind = if !d.timed {
                    "Plain text"
                } else if d.lines.iter().any(|l| !l.spans.is_empty()) {
                    "Word timing"
                } else {
                    "Line timing"
                };
                format!(
                    "{kind} · {} lines · {}",
                    d.lines.len(),
                    assets
                        .origin
                        .as_ref()
                        .map_or("Embedded".into(), |p| p.display().to_string())
                )
            });
        ui.label(status);
        if assets.manual_failed {
            ui.colored_label(
                crate::theme::WARNING,
                "Linked lyrics unavailable. Using automatic lookup.",
            );
        }
    } else {
        ui.label(if load.pending() {
            "Loading…"
        } else {
            "Open a track to link lyrics."
        });
    }
}
