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
}

impl PlayerApp {
    pub(super) fn sync_lyrics(&mut self, ctx: &egui::Context) {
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
                        prefs.folder = file.path().to_owned();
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
                prefs.style.controls(ui, false);
                ui.separator();
                ui.heading("Source");
                let path = &state.load.path;
                if let Some(assets) = state.load.get() {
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
                    ui.label(if state.load.pending() {
                        "Loading…"
                    } else {
                        "Open a track to link lyrics."
                    });
                }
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
    fn current_assets(&self) -> Option<&Arc<crate::lyrics::Assets>> {
        if self.demo
            || self.lyrics.load.request != Some(self.decoder.request_id())
            || self.cursor.as_ref()?.entry.source.path() != self.lyrics.load.path
        {
            return None;
        }
        self.lyrics.load.get()
    }
    pub(super) fn playback_lyrics(&self, aspect: f32) -> Option<Frame> {
        let assets = self.current_assets()?;
        let doc = assets.lyrics.as_ref()?;
        let style = self.preferences.lyrics.style;
        if style.mode == Mode::Off {
            return None;
        }
        let metrics = self.decoder.snapshot().metrics()?;
        let sample = if self
            .output
            .is_configured_for_playback(self.decoder.request_id(), self.decoder.playback_epoch())
        {
            self.output.snapshot().playhead_frames()
        } else {
            metrics.target_frame()
        };
        let ms = doc.clock(
            milliseconds(sample, metrics.sample_rate()),
            self.lyric_offset(),
        );
        Some(Frame::new(
            assets.clone(),
            style,
            Pose::of(style),
            ms,
            self.lyrics.page,
            aspect,
        ))
    }
    pub(super) fn interact_lyrics(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        frame: &Frame,
    ) {
        let Some(doc) = &frame.assets.lyrics else {
            return;
        };
        if !doc.timed
            && response.hovered()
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
        if !response.hovered() {
            return;
        }
        let Some(target) = ui
            .input(|i| i.pointer.hover_pos())
            .and_then(|pos| frame.hit(pos, response.rect))
        else {
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if !response.clicked() {
            return;
        }
        match target {
            Target::Cover => self.lyrics.zoom = true,
            Target::Line(i) if !doc.timed => self.lyrics.page = i,
            Target::Line(i) => {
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
        let style = self.preferences.lyrics.style;
        if !style.cover
            || style.mode.full() && self.current_assets().is_some_and(|a| a.lyrics.is_some())
        {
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
        if !self.lyrics.zoom {
            return;
        }
        let Some(texture) = self.cover_texture(ctx) else {
            return;
        };
        let r = egui::Modal::new(egui::Id::new("album-zoom")).show(ctx, |ui| {
            let size = texture.size_vec2();
            let bounds = ctx.content_rect().size() * 0.77;
            ui.add(
                egui::Image::new((
                    texture.id(),
                    size * (bounds.x / size.x).min(bounds.y / size.y),
                ))
                .sense(egui::Sense::click()),
            )
            .clicked()
        });
        if r.inner || r.should_close() {
            self.lyrics.zoom = false;
        }
    }
}
