use super::{DialogWake, PlayerApp, egui};
use crate::lyrics::{Link, Loader};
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
}

impl PlayerApp {
    pub(super) fn sync_lyrics(&mut self, ctx: &egui::Context) {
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
