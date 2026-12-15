//! Native export controls. UI durations and positions are rounded only where they enter or leave the sample clock.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "egui coordinates, timer fractions and clamped GUI time inputs are floating point; actual media timing is integer"
)]
use super::{PlayerApp, theme, ui_kit};
use crate::{
    backend::{OutputSettings, SpatialBackendKind, offline::Timeline},
    decoder::{DecodePhase, DecoderController, PlaybackSource},
    export::{
        self,
        composition::{Composition, Stage, timecode},
        config::{Config, Curve, Motion, Quality, SIZES, Sound},
        monitor::{PreviewRenderer, preview_peak, preview_samples},
        preview::Preview,
        render::Gpu,
    },
    scene3d::camera::{Camera, Preset, ProjectionMode},
};
use eframe::{
    egui::{self, Align, Layout, Rect, RichText, Stroke, vec2},
    egui_wgpu::{
        RenderState,
        hdr::{HdrState, HdrSurfaces},
    },
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

struct Job {
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<export::Progress>>>,
    handle: Option<thread::JoinHandle<Result<(), String>>>,
    path: PathBuf,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(super) struct Window {
    source: PlaybackSource,
    lyrics: crate::lyrics::Loader,
    stage: Stage,
    audio: OutputSettings,
    rate: u32,
    total: u64,
    bounds: [u64; 2],
    clip: bool,
    playing: bool,
    editing_pan: Option<usize>,
    closing: bool,
    frame: u64,
    last: Instant,
    carry: f64,
    preview: Option<Preview>,
    preview_renderer: PreviewRenderer,
    path: PathBuf,
    job: Option<Job>,
    message: String,
    completed: Option<PathBuf>,
    probe: Option<thread::JoinHandle<Result<u64, String>>>,
    probe_stop: Arc<AtomicBool>,
}
impl Drop for Window {
    fn drop(&mut self) {
        self.probe_stop.store(true, Ordering::Relaxed);
    }
}

impl PlayerApp {
    pub(super) fn toggle_export(&mut self) {
        if let Some(window) = &mut self.export_window {
            window.request_close();
            if window.job.is_none() {
                self.export_window = None;
            }
        } else {
            self.open_export();
        }
    }

    fn capture_lyrics(
        &mut self,
        source: &PlaybackSource,
    ) -> (crate::lyrics::Loader, Option<Arc<crate::lyrics::Assets>>) {
        let lyrics = if source.path() == Some(self.lyrics.load.path.as_path())
            && self.lyrics.load.request == Some(self.decoder.request_id())
        {
            self.lyrics.load.clone()
        } else {
            crate::lyrics::Loader::default()
        };
        // Resolve exactly the snapshot passed to the stage. A pending load
        // retains the requested layout until its result arrives in show().
        let assets = lyrics.get().cloned();
        let style = self.preferences.lyrics.style;
        self.preferences.video_export.lyrics = if assets.is_none() && lyrics.request.is_some() {
            style
        } else {
            style.for_assets(assets.as_deref())
        };
        self.preferences.video_export.lyric_offset = self.lyric_offset();
        self.preferences.video_export.lyric_page = self.lyrics.page;
        self.preferences.video_export.cover_badge = false;
        (lyrics, assets)
    }
    pub(super) fn open_export(&mut self) {
        if self.export_window.is_some() {
            return;
        }
        let Some(source) = self.playback_source() else {
            return;
        };
        let (lyrics, assets) = self.capture_lyrics(&source);
        let Some(metrics) = self.decoder.snapshot().metrics() else {
            return;
        };
        let rate = metrics.sample_rate();
        if rate == 0 {
            return;
        }
        let total = metrics.duration_frames().unwrap_or(0);
        let title = source.path().and_then(Path::file_stem).map_or_else(
            || "Spatial audio demo".into(),
            |s| s.to_string_lossy().into_owned(),
        );
        let cfg = &self.preferences.video_export;
        let home =
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let movies = home
            .as_ref()
            .map(|p| p.join(if cfg!(windows) { "Videos" } else { "Movies" }));
        let dir = Some(cfg.directory.as_path())
            .filter(|p| p.is_dir())
            .or_else(|| movies.as_deref().filter(|p| p.is_dir()))
            .or_else(|| home.as_deref().filter(|p| p.is_dir()))
            .or_else(|| source.path().and_then(Path::parent))
            .unwrap_or_else(|| Path::new("."));
        let path = dir.join(format!(
            "{title} - object view.{}",
            if cfg.prores { "mov" } else { "mp4" }
        ));
        let mut audio = self.output.settings().clone();
        audio.mode = SpatialBackendKind::SafBinaural;
        let room = super::room_settings::room_view_of(
            &audio,
            true,
            &mut self.room_geometry,
            metrics.scene_signature().and_then(|s| s.apac_array),
        )
        .map(|room| {
            room.with_placement(
                None,
                crate::head_tracking::Quaternion::default(),
                audio.room_screen.mapping(),
            )
        });
        let stage = Stage {
            assets,
            title,
            camera: cfg.base_camera.map_or(self.camera, Camera::from_state),
            figure: crate::scene3d::figure::Figure::default(),
            seated: self.listener_seated,
            fade_silent: self.fade_silent_objects,
            room,
            skin: self.skins.active.clone().map(Arc::new),
        };
        let stop = Arc::new(AtomicBool::default());
        let probe = if total == 0 {
            let source = source.clone();
            let cancel = stop.clone();
            Some(thread::spawn(move || source_duration(&source, &cancel)))
        } else {
            None
        };
        self.export_window = Some(Window {
            lyrics,
            source,
            stage,
            audio,
            rate,
            total,
            bounds: [0, total],
            clip: false,
            playing: true,
            editing_pan: None,
            closing: false,
            frame: 0,
            last: Instant::now(),
            carry: 0.,
            preview: None,
            preview_renderer: PreviewRenderer::default(),
            path,
            job: None,
            message: String::new(),
            completed: None,
            probe,
            probe_stop: stop,
        });
    }
    pub(super) fn draw_export(&mut self, ctx: &egui::Context, render: &RenderState) {
        let Some(w) = &mut self.export_window else {
            return;
        };
        let gpu = Gpu {
            device: render.device.clone(),
            queue: render.queue.clone(),
            adapter: render.adapter.clone(),
        };
        let open = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("export-video"),
            egui::ViewportBuilder::default()
                .with_title("Export Video")
                .with_inner_size([1170., 780.])
                .with_min_inner_size([900., 620.]),
            |ui, _| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    w.request_close();
                }
                if w.closing && w.job.is_none() {
                    return false;
                }
                if w.closing {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                w.show(
                    ui,
                    &mut self.preferences.video_export,
                    &gpu,
                    &render.hdr,
                    self.camera,
                );
                !w.closing || w.job.is_some()
            },
        );
        if !open {
            self.export_window = None;
        }
    }
}

fn source_duration(source: &PlaybackSource, stop: &AtomicBool) -> Result<u64, String> {
    let mut d = DecoderController::new();
    d.ensure_open_source(source);
    let reader = d.scene_reader();
    let mut last = 0;
    loop {
        crate::backend::offline::check_cancel(stop)?;
        d.poll();
        if let Some(n) = d
            .snapshot()
            .metrics()
            .and_then(crate::decoder::DecodeMetrics::duration_frames)
        {
            return Ok(n);
        }
        if matches!(
            d.snapshot().phase(),
            DecodePhase::Failed | DecodePhase::Unavailable
        ) {
            return Err(d.snapshot().detail().unwrap_or("Cannot open source").into());
        }
        if let Some(b) = reader.try_pop() {
            last = last.max((b.start_frame() + i64::from(b.duration_frames())).max(0) as u64);
        } else if reader.is_end_of_stream() {
            return Ok(last);
        } else {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

fn motion_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: &str,
) {
    ui.scope(|ui| {
        // egui's slider_width covers only the rail. The editor and label are
        // additional widgets, both of which must fit inside the card.
        let measure = |text: String, style: &egui::TextStyle| {
            ui.painter()
                .layout_no_wrap(text, style.resolve(ui.style()), theme::TEXT)
                .size()
                .x
                .ceil()
        };
        let editor = (measure(
            format!("{:.2}", range.end()),
            &ui.style().drag_value_text_style,
        ) + 2.0 * ui.spacing().button_padding.x)
            .max(ui.spacing().interact_size.x);
        let reserved = editor
            + measure(label.to_owned(), &egui::TextStyle::Body)
            + 2.0 * ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = (ui.available_width() - reserved)
            .max(32.0)
            .min(ui.spacing().slider_width);
        ui.visuals_mut().widgets.inactive.bg_fill = theme::BORDER;
        ui.add(
            egui::Slider::new(value, range)
                .text(label)
                .trailing_fill(true),
        );
    });
}

/// What the preview's display can show of an HDR export: whether its headroom
/// holds the brightest level 1:1, or the preview compresses it.
fn display_status(
    c: &Config,
    stage: &Stage,
    surface: HdrState,
) -> Option<(String, ui_kit::BadgeTone)> {
    use ui_kit::BadgeTone;
    if !c.hdr {
        return None;
    }
    Some(match surface {
        HdrState::Active(target) => {
            let needed = preview_peak(c, stage);
            if target.headroom >= needed {
                (
                    format!("Headroom {:.1}× · 1:1", target.headroom),
                    BadgeTone::Success,
                )
            } else {
                (
                    format!(
                        "Headroom {:.1}× · compressed, needs {needed:.1}×",
                        target.headroom
                    ),
                    BadgeTone::Warning,
                )
            }
        }
        HdrState::Pending => ("Requesting HDR display…".into(), BadgeTone::Neutral),
        HdrState::Unsupported | HdrState::Off => (
            "SDR preview · HDR levels unavailable".into(),
            BadgeTone::Warning,
        ),
    })
}

// The transport row can barely fit its controls at minimum width. Keep the
// display status with the title, where even the long warning has room.
fn preview_heading(ui: &mut egui::Ui, c: &Config, stage: &Stage, surface: HdrState) {
    ui.horizontal_wrapped(|ui| {
        ui_kit::section_title(ui, "Composition preview");
        if let Some((text, tone)) = display_status(c, stage, surface) {
            ui_kit::badge(ui, &text, tone);
        }
    });
}

fn preview_camera_input(ui: &egui::Ui, rect: Rect, camera: &mut Camera) {
    let response = ui.interact(rect, ui.id().with("camera-drag"), egui::Sense::drag());
    if response.dragged() {
        let d = response.drag_motion();
        camera.orbit([d.x, d.y]);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            camera.zoom(scroll);
        }
    }
}

/// The Paper row's presets, in nits.
const PAPER_PRESETS: [u32; 4] = [80, 100, 120, 203];

fn hdr_controls(ui: &mut egui::Ui, c: &mut Config, stage: &Stage) {
    ui.add_enabled_ui(c.hdr, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Peak").color(theme::MUTED));
            for n in [400, 600, 1000] {
                ui.selectable_value(&mut c.peak, n, format!("{n} nit"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Paper").color(theme::MUTED))
                .on_hover_text("Sets the stage and meter panel papers together.");
            for n in PAPER_PRESETS {
                let on = c.levels.stage == n && c.levels.panel() == n;
                let text = if n == 203 {
                    "203 nit".to_owned()
                } else {
                    n.to_string()
                };
                if ui.selectable_label(on, text).clicked() {
                    c.levels.stage = n;
                    c.levels.panel = n;
                }
            }
        });
        ui_kit::hairline(ui);
        hdr_levels(ui, c, stage);
    });
}

/// One row of "HDR element levels": a swatch, a name, the nit readout and a
/// full-width slider under them. A highlight above Peak shows at Peak and says
/// so; dragging stores the new value.
fn level_row(
    ui: &mut egui::Ui,
    (fill, line): (egui::Color32, egui::Color32),
    name: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    extra: impl FnOnce(&mut egui::Ui) -> bool,
) {
    let top = *range.end();
    let mut shown = (*value).min(top);
    let mut enabled = true;
    ui.horizontal(|ui| {
        let (swatch, _) = ui.allocate_exact_size(vec2(13., 13.), egui::Sense::hover());
        ui.painter().rect(
            swatch,
            0.,
            fill,
            Stroke::new(1., line),
            egui::StrokeKind::Inside,
        );
        ui.label(name);
        enabled = extra(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(format!("{shown} nit")).monospace());
            if *value > top {
                ui.label(
                    RichText::new(format!("{value} → capped"))
                        .monospace()
                        .small()
                        .color(theme::WARNING),
                )
                .on_hover_text(
                    "Peak caps this level. The stored value returns with a higher Peak.",
                );
            }
        });
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        ui.visuals_mut().widgets.inactive.bg_fill = theme::BORDER;
        let slider = egui::Slider::new(&mut shown, range)
            .show_value(false)
            .trailing_fill(true);
        if ui.add_enabled(enabled, slider).changed() {
            *value = shown;
        }
    });
}

fn lyric_levels(ui: &mut egui::Ui, c: &mut Config, stage: &Stage) {
    use export::config::{HIGHLIGHT_FLOOR_NITS, PAPER_NITS};
    let style = stage.lyric_style(c);
    let l = &mut c.levels;
    let paper = (theme::SURFACE, theme::MUTED);
    if style.mode != crate::lyrics::Mode::Off {
        let label = if stage.has_lyrics() {
            "Lyric white"
        } else {
            "Credits white"
        };
        level_row(ui, paper, label, &mut l.lyrics, PAPER_NITS, |_| true);
    }
    if style.cover_on_stage() || (c.cover_badge && !style.mode.full()) {
        level_row(ui, paper, "Cover white", &mut l.artwork, PAPER_NITS, |_| {
            true
        });
    }
    if style.mode == crate::lyrics::Mode::Off || !stage.has_lyrics() {
        return;
    }
    level_row(
        ui,
        (theme::ACCENT, theme::INK),
        "Lyric highlight",
        &mut l.sung,
        HIGHLIGHT_FLOOR_NITS..=c.peak,
        |_| true,
    );
}

/// Per-element HDR papers and highlight ceilings.
fn hdr_levels(ui: &mut egui::Ui, c: &mut Config, stage: &Stage) {
    use export::config::{HIGHLIGHT_FLOOR_NITS, Levels, PAPER_NITS, Rolloff};
    let peak = c.peak;
    let l = &c.levels;
    let summary = format!(
        "{} / {} / {} / {}",
        l.stage,
        l.objects.min(peak),
        l.trails.min(peak),
        l.tips.min(peak)
    );
    egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        ui.id().with("hdr-element-levels"),
        true,
    )
    .show_header(ui, |ui| {
        ui.label("HDR element levels");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(RichText::new(summary).monospace().color(theme::MUTED)).truncate(),
            );
        });
    })
    .body(|ui| {
        let l = &mut c.levels;
        let paper = (theme::SURFACE, theme::MUTED);
        level_row(ui, paper, "Stage paper", &mut l.stage, PAPER_NITS, |_| true);
        if l.linked {
            l.panel = l.stage;
        }
        let linked = &mut l.linked;
        level_row(ui, paper, "Meter panel", &mut l.panel, PAPER_NITS, |ui| {
            ui.checkbox(linked, RichText::new("Link").color(theme::MUTED))
                .on_hover_text("Follow the stage paper.");
            !*linked
        });
        lyric_levels(ui, c, stage);
        let highlight = HIGHLIGHT_FLOOR_NITS..=peak;
        let l = &mut c.levels;
        let trail = egui::Color32::from_rgb(220, 181, 146);
        level_row(
            ui,
            (theme::ACCENT, theme::INK),
            "Objects peak",
            &mut l.objects,
            highlight.clone(),
            |_| true,
        );
        level_row(
            ui,
            (trail, theme::MUTED),
            "Trails peak",
            &mut l.trails,
            highlight.clone(),
            |_| true,
        );
        level_row(
            ui,
            (theme::WARNING, theme::INK),
            "Meter tips",
            &mut l.tips,
            highlight,
            |_| true,
        );
        ui_kit::hairline(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Highlight roll-off").color(theme::MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(match l.rolloff {
                        Rolloff::Hue => "Hue-preserving",
                        Rolloff::Luminance => "Luminance-matched",
                    })
                    .color(theme::MUTED),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut l.rolloff, Rolloff::Hue, "Pure hue")
                .on_hover_text("The strongest primary reaches the level; colours stay exact.");
            ui.selectable_value(&mut l.rolloff, Rolloff::Luminance, "True nit (warm glow)")
                .on_hover_text(
                    "The luminance reaches the level; past Peak a colour warms toward white.",
                );
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Peak caps all element sliders").color(theme::MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Reset").clicked() {
                    *l = Levels::default();
                }
            });
        });
    });
}

pub(super) fn footer_panel() -> egui::Panel {
    egui::Panel::bottom("export-actions")
        .exact_size(102.)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(theme::SURFACE).inner_margin(10.))
}

enum FooterAction<'a> {
    Choose,
    Start,
    Reveal(&'a Path),
}

fn idle_controls<'a>(
    ui: &mut egui::Ui,
    path: &Path,
    estimate: &str,
    message: &str,
    can_export: bool,
    completed: Option<&'a Path>,
) -> Option<FooterAction<'a>> {
    let mut action = None;
    ui.horizontal(|ui| {
        if ui.button("Choose…").clicked() {
            action = Some(FooterAction::Choose);
        }
        ui.add(egui::Label::new(path.to_string_lossy()).truncate());
    });
    // Reserve the action buttons first. The estimate and result share the
    // remaining width so a status change never adds a third row.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .add_enabled(
                can_export,
                egui::Button::new(RichText::new("Export Video").color(theme::SURFACE))
                    .fill(theme::ACCENT),
            )
            .clicked()
        {
            action = Some(FooterAction::Start);
        }
        if let Some(path) = completed
            && ui
                .button(if cfg!(windows) {
                    "Show in Explorer"
                } else {
                    "Reveal in Finder"
                })
                .clicked()
        {
            action = Some(FooterAction::Reveal(path));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.monospace(estimate);
            if !message.is_empty() {
                ui.separator();
                ui.add(egui::Label::new(message).truncate());
            }
        });
    });
    action
}

fn progress_controls(
    ui: &mut egui::Ui,
    progress: Option<&export::Progress>,
    fps: u32,
) -> egui::Response {
    if let Some(p) = progress {
        let fraction = (p.frames as f64 / p.total.max(1) as f64).min(1.);
        ui.add(
            egui::ProgressBar::new(fraction as f32)
                .text(format!("{} · {} / {} frames", p.stage, p.frames, p.total)),
        );
    } else {
        ui.label("Preparing export…");
    }
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ui_kit::CONTROL_HEIGHT),
        Layout::right_to_left(Align::Center),
        |ui| {
            let stop = ui_kit::danger_button(ui, "Stop");
            if let Some(p) = progress.filter(|p| p.elapsed > 0. && p.frames > 0) {
                ui.monospace(format!(
                    "{:.2}× realtime   ·   {:.0}s remaining",
                    p.frames as f64 / p.elapsed / f64::from(fps),
                    p.elapsed * p.total.saturating_sub(p.frames) as f64 / p.frames as f64
                ));
            }
            stop
        },
    )
    .inner
}

impl Window {
    fn request_close(&mut self) {
        self.closing = true;
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    fn timeline(&self, c: &Config) -> Timeline {
        let [start, end] = if self.clip {
            self.bounds
        } else {
            [0, self.total]
        };
        Timeline {
            start,
            end,
            rate: self.rate,
            fps: c.fps,
        }
    }
    fn show(
        &mut self,
        root: &mut egui::Ui,
        c: &mut Config,
        gpu: &Gpu,
        hdr: &HdrSurfaces,
        live_camera: Camera,
    ) {
        if self
            .probe
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
        {
            match self
                .probe
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Duration scan failed".into()))
            {
                Ok(n) => {
                    self.total = n;
                    self.bounds = [0, n];
                }
                Err(e) => self.message = e,
            }
        }
        let mut done = None;
        if let Some(job) = &mut self.job
            && job
                .handle
                .as_ref()
                .is_some_and(std::thread::JoinHandle::is_finished)
        {
            done = Some((
                job.path.clone(),
                job.handle
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err("Export worker failed".into())),
            ));
        }
        if let Some((path, result)) = done {
            self.job = None;
            match result {
                Ok(()) => {
                    self.completed = Some(path);
                    self.message = "Export complete".into();
                }
                Err(e) => self.message = e,
            }
        }
        if self.stage.assets.is_none()
            && let Some(assets) = self.lyrics.get()
        {
            self.stage.assets = Some(assets.clone());
            c.lyrics = self.stage.lyric_style(c);
        }
        footer_panel().show(root, |ui| self.footer(ui, c, gpu));
        self.settings_panel(root, c, |samples| gpu.supports(samples), live_camera);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND).inner_margin(12.))
            .show(root, |ui| self.canvas(ui, c, gpu, hdr));
        if self.editing_pan.is_none() {
            c.base_camera = Some(self.stage.camera.state());
        }
        if self.playing || self.preview.is_some() || self.job.is_some() || self.probe.is_some() {
            root.ctx()
                .request_repaint_after(Duration::from_millis(if self.playing { 16 } else { 100 }));
        }
    }

    pub(super) fn settings_panel(
        &mut self,
        root: &mut egui::Ui,
        c: &mut Config,
        supports_msaa: impl Fn(u32) -> bool,
        live_camera: Camera,
    ) {
        let busy = self.job.is_some();
        egui::Panel::right("export-controls")
            .exact_size((root.available_width() * 0.4).min(430.0))
            .resizable(false)
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND).inner_margin(8.))
            .show(root, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if c.lyrics.mode != crate::lyrics::Mode::Page {
                                self.camera_controls(ui, c, live_camera);
                                self.stage_controls(ui, c);
                            }
                            self.lyric_controls(ui, c);
                            if c.lyrics.mode == crate::lyrics::Mode::Page
                                && self.editing_pan.take().is_some()
                            {
                                // The angle was only a draft. Restore the camera from
                                // before the edit without changing either pan endpoint.
                                self.stage.camera =
                                    c.base_camera.map_or(live_camera, Camera::from_state);
                            }
                            self.audio_controls(ui, c);
                            self.video_controls(ui, c, &supports_msaa);
                        });
                    });
            });
    }
    fn camera_controls(&mut self, ui: &mut egui::Ui, c: &mut Config, live_camera: Camera) {
        ui_kit::section_title(ui, "Camera & motion");
        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let persp = self.stage.camera.projection_mode() == ProjectionMode::Perspective;
                let ortho_clicked = ui.selectable_label(!persp, "Ortho").clicked();
                let persp_clicked = ui.selectable_label(persp, "Persp").clicked();
                if (ortho_clicked && persp) || (persp_clicked && !persp) {
                    self.stage.camera.toggle_projection();
                }
                if ui.button("Sync from player").clicked() {
                    self.stage.camera = live_camera;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (p, name) in [
                    (Preset::Iso, "Iso"),
                    (Preset::Back, "Back"),
                    (Preset::Side, "Side"),
                    (Preset::Top, "Top"),
                ] {
                    if ui.button(name).clicked() {
                        self.stage
                            .camera
                            .apply_preset(p, c.size[0] as f32 / c.size[1] as f32);
                        self.stage.camera.advance(1.);
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (m, name) in [
                    (Motion::Static, "Static"),
                    (Motion::Sway, "Gentle sway"),
                    (Motion::Orbit, "360° orbit"),
                    (Motion::Pan, "2-point pan"),
                ] {
                    if ui.selectable_value(&mut c.motion, m, name).changed() {
                        self.editing_pan = None;
                    }
                }
            });
            ui.allocate_ui(vec2(ui.available_width(), 100.), |ui| match c.motion {
                Motion::Static => {
                    ui.label("Drag the preview to set the view.");
                }
                Motion::Sway => {
                    motion_slider(ui, &mut c.sway[0], 0.0..=60., "Yaw ±°");
                    motion_slider(ui, &mut c.sway[1], 0.0..=20., "Pitch ±°");
                    motion_slider(ui, &mut c.sway_period, 4.0..=60., "Period (s)");
                    ui.horizontal_wrapped(|ui| {
                        for (v, n) in [
                            (Curve::Sine, "Sine"),
                            (Curve::EaseSquared, "Ease²"),
                            (Curve::Linear, "Linear"),
                        ] {
                            ui.selectable_value(&mut c.curve, v, n);
                        }
                    });
                }
                Motion::Orbit => {
                    motion_slider(ui, &mut c.orbit_period, 12.0..=120., "Period (s)");
                    motion_slider(ui, &mut c.orbit_pitch, 0.0..=18., "Pitch wave °");
                    ui.checkbox(&mut c.clockwise, "Clockwise");
                }
                Motion::Pan => {
                    for (i, point) in c.pan.iter_mut().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(format!("{:+.0}° / {:+.0}°", point[0], point[1]));
                            let editing = self.editing_pan == Some(i);
                            if ui
                                .button(if editing {
                                    "Use this angle"
                                } else if i == 0 {
                                    "Edit start"
                                } else {
                                    "Edit end"
                                })
                                .clicked()
                            {
                                if editing {
                                    *point = [
                                        self.stage.camera.azimuth_degrees(),
                                        self.stage.camera.elevation_degrees(),
                                    ];
                                    self.editing_pan = None;
                                } else {
                                    if self.editing_pan.is_none() {
                                        c.base_camera = Some(self.stage.camera.state());
                                    }
                                    self.stage.camera =
                                        self.stage.camera.with_angles(point[0], point[1]);
                                    self.editing_pan = Some(i);
                                    self.playing = false;
                                }
                            }
                        });
                    }
                }
            });
        });
    }
    fn stage_controls(&self, ui: &mut egui::Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Stage overlays");
        ui_kit::card(ui, |ui| {
            ui.add_enabled_ui(!self.stage.lyric_style(c).hides_objects(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut c.labels, "Object IDs")
                        .on_hover_text("Show channel names or object numbers on the faces.");
                    ui.add_enabled_ui(c.labels, |ui| ui.checkbox(&mut c.db, "Include level"));
                });
                ui.checkbox(&mut c.trails, "Trails and ground marks");
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut c.meters, "Meters");
                ui.selectable_value(&mut c.right, false, "Bottom");
                ui.selectable_value(&mut c.right, true, "Right");
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.readout, super::MeterReadout::Momentary, "LUFS-M");
                ui.selectable_value(&mut c.readout, super::MeterReadout::Fast, "Fast");
            });
            ui.checkbox(&mut c.hud, "Title and timecode");
            ui.add_enabled_ui(self.stage.room.is_some(), |ui| {
                ui.checkbox(&mut c.room, "Physical room")
            });
        });
    }
    fn lyric_controls(&self, ui: &mut egui::Ui, c: &mut Config) {
        use crate::lyrics::Mode;
        if self.lyrics.pending() {
            ui.label("Loading lyrics and cover…");
            return;
        }
        let Some(assets) = &self.stage.assets else {
            return;
        };
        if assets.art.is_none() && assets.lyrics.is_none() {
            return;
        }
        ui_kit::section_title(ui, "Lyrics & cover");
        ui_kit::card(ui, |ui| {
            c.lyrics.controls(ui, Some(assets));
            if let Some(doc) = &assets.lyrics
                && c.lyrics.mode != Mode::Off
            {
                ui.horizontal_wrapped(|ui| {
                    if doc.timed {
                        ui.label("Offset");
                        ui.add(
                            egui::DragValue::new(&mut c.lyric_offset)
                                .speed(10.)
                                .range(-600_000..=600_000)
                                .suffix(" ms"),
                        );
                    } else {
                        ui.label("Static line");
                        let mut line = c.lyric_page + 1;
                        if ui
                            .add(egui::DragValue::new(&mut line).range(1..=doc.lines.len()))
                            .changed()
                        {
                            c.lyric_page = line.saturating_sub(1);
                        }
                    }
                });
            }
            if assets.art.is_some() && !c.lyrics.mode.full() && !c.lyrics.cover_on_stage() {
                ui_kit::toggle_row(ui, "Cover in upper left", None, &mut c.cover_badge);
            }
        });
    }
    fn audio_controls(&self, ui: &mut egui::Ui, c: &mut Config) {
        ui_kit::section_title(ui, "Audio track");
        ui_kit::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.sound, true, "Binaural stereo");
                ui.selectable_value(&mut c.sound, false, "Video only");
            });
            ui.add_enabled_ui(c.sound, |ui| {
                ui.label(format!("Renderer · {:?}", self.audio.binaural_renderer));
                ui.add_enabled_ui(self.audio.headphones.ready(), |ui| {
                    ui.checkbox(&mut c.headphones, "Include headphone HpTF")
                });
                ui.horizontal_wrapped(|ui| {
                    let mode = if c.prores {
                        &mut c.mov_audio
                    } else {
                        &mut c.mp4_audio
                    };
                    ui.selectable_value(mode, Sound::Aac, "AAC 320k");
                    ui.selectable_value(mode, Sound::Alac, "ALAC 24");
                    if !c.prores {
                        ui.selectable_value(mode, Sound::Flac, "FLAC 24");
                    }
                });
                ui.checkbox(&mut c.normalize, "Normalize clip to −14 LUFS");
            });
        });
    }
    fn video_controls(
        &mut self,
        ui: &mut egui::Ui,
        c: &mut Config,
        supports_msaa: &impl Fn(u32) -> bool,
    ) {
        ui_kit::section_title(ui, "Video format, color & encoder");
        ui_kit::card(ui, |ui| {
            let was = c.prores;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.prores, false, "MP4 · HEVC Main 10");
                ui.selectable_value(&mut c.prores, true, "MOV · ProRes 422");
            });
            if c.prores != was {
                self.path
                    .set_extension(if c.prores { "mov" } else { "mp4" });
                if c.prores && c.mp4_audio == Sound::Flac {
                    c.mov_audio = Sound::Alac;
                    self.message = "MOV lossless track · ALAC 24-bit".into();
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut c.hdr, false, "SDR · Rec.709");
                let label = if c.prores {
                    "HDR · HLG"
                } else {
                    "Dolby Vision 8.4 · HLG"
                };
                ui.selectable_value(&mut c.hdr, true, label);
            });
            hdr_controls(ui, c, &self.stage);
            egui::ComboBox::from_label("Resolution")
                .selected_text(format!("{} × {}", c.size[0], c.size[1]))
                .show_ui(ui, |ui| {
                    for s in SIZES {
                        ui.selectable_value(&mut c.size, s, format!("{} × {}", s[0], s[1]));
                    }
                });
            ui.horizontal_wrapped(|ui| {
                for fps in [30, 60, 120] {
                    ui.selectable_value(&mut c.fps, fps, format!("{fps} fps"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("MSAA");
                for n in [4, 8] {
                    ui.add_enabled_ui(supports_msaa(n), |ui| {
                        ui.selectable_value(&mut c.samples, n, format!("{n}×"))
                    });
                }
            });
            ui.add_enabled_ui(!c.prores, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (q, n) in [
                        (Quality::Standard, "Standard"),
                        (Quality::High, "High"),
                        (Quality::Archival, "Archival"),
                    ] {
                        ui.selectable_value(&mut c.quality, q, n);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut c.software, false, "Auto · hardware first");
                    ui.selectable_value(&mut c.software, true, "External x265");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("ffmpeg");
                    let mut path = c.ffmpeg.to_string_lossy().into_owned();
                    if ui
                        .add(egui::TextEdit::singleline(&mut path).desired_width(150.))
                        .changed()
                    {
                        c.ffmpeg = path.into();
                    }
                    if ui.button("Browse…").clicked()
                        && let Some(p) = rfd::FileDialog::new().pick_file()
                    {
                        c.ffmpeg = p;
                    }
                });
            });
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui, c: &Config, gpu: &Gpu, hdr: &HdrSurfaces) {
        let viewport = ui.ctx().viewport_id();
        let surface = hdr.state(viewport);
        let samples = if c.hdr || matches!(surface, HdrState::Active(_)) {
            preview_samples(c.samples, |n| gpu.supports(n))
        } else {
            None
        };
        hdr.request(viewport, c.hdr && samples.is_some());
        let now = Instant::now();
        let delta = (now - self.last).as_secs_f64();
        self.last = now;
        preview_heading(ui, c, &self.stage, hdr.state(viewport));
        if self.total == 0 {
            ui.label("Reading source duration…");
            return;
        }
        let t = self.timeline(c);
        if self.preview.as_ref().is_none_or(|p| {
            p.timeline.start != t.start || p.timeline.end != t.end || p.timeline.fps != t.fps
        }) {
            self.preview = None;
            self.frame = 0;
            self.carry = 0.;
            match Preview::new(self.source.clone(), t) {
                Ok(p) => self.preview = Some(p),
                Err(e) => {
                    self.message = e;
                    return;
                }
            }
        }
        let preview = self.preview.as_ref().unwrap();
        // Do not run the clock ahead of the first decoded picture during preroll.
        let frame = preview.picture();
        if self.playing && frame.is_some() {
            self.carry += delta.min(0.25) * f64::from(c.fps);
            self.frame = (self.frame + self.carry as u64) % t.frame_count().max(1);
            self.carry = self.carry.fract();
        }
        preview.seek(self.frame);
        let width = ui.available_width();
        let height = (ui.available_height() - 135.).max(100.);
        let aspect = c.size[0] as f32 / c.size[1] as f32;
        let (space, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
        let w = width.min(height * aspect);
        let rect = Rect::from_center_size(space.center(), vec2(w, w / aspect));
        let page = self.stage.lyric_style(c).mode == crate::lyrics::Mode::Page;
        if !page {
            preview_camera_input(ui, rect, &mut self.stage.camera);
        }
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0., theme::BACKGROUND);
        let static_pose;
        let c = if self.editing_pan.is_some() {
            static_pose = Config {
                motion: Motion::Static,
                ..c.clone()
            };
            &static_pose
        } else {
            c
        };
        if let Some((index, pic)) = frame {
            let picture = Composition {
                settings: c,
                stage: &self.stage,
                frame: &pic,
                seconds: index as f64 / f64::from(t.fps),
                source_seconds: t.sample(index) as f64 / f64::from(t.rate),
                duration: t.motion_duration(),
            };
            self.preview_renderer
                .paint(&painter, rect, &picture, gpu, surface, samples);
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                preview
                    .error()
                    .unwrap_or_else(|| "Preparing preview…".into()),
                egui::FontId::proportional(13.),
                theme::MUTED,
            );
        }
        painter.rect_stroke(
            rect,
            0.,
            Stroke::new(1., theme::BORDER),
            egui::StrokeKind::Inside,
        );
        self.preview_controls(ui, c, t);
        self.trim_timeline(ui, c);
        if !page {
            self.motion_readout(ui, c, t);
        }
    }

    fn preview_controls(&mut self, ui: &mut egui::Ui, c: &Config, t: Timeline) {
        ui.horizontal(|ui| {
            if ui
                .button(if self.playing { "Pause" } else { "Play" })
                .clicked()
            {
                self.playing = !self.playing;
            }
            if ui.button("Reset").clicked() {
                self.frame = 0;
            }
            ui.monospace(timecode(
                t.sample(self.frame) as f64 / f64::from(t.rate),
                c.fps,
            ));
            ui.selectable_value(&mut self.clip, false, "Full");
            ui.selectable_value(&mut self.clip, true, "Clip");
        });
    }

    fn motion_readout(&self, ui: &mut egui::Ui, c: &Config, t: Timeline) {
        let duration = t.motion_duration();
        let seconds = self.frame as f64 / f64::from(c.fps);
        let camera = c.camera(self.stage.camera, seconds, duration);
        ui.horizontal(|ui| {
            let (wave, _) = ui.allocate_exact_size(vec2(145., 22.), egui::Sense::hover());
            let interval = match c.motion {
                Motion::Sway => f64::from(c.sway_period),
                Motion::Orbit => f64::from(c.orbit_period),
                _ => duration,
            };
            let points = (0..=50)
                .map(|i| {
                    let frac = i as f32 / 50.;
                    let a = c.camera(self.stage.camera, interval * f64::from(frac), duration);
                    egui::pos2(
                        wave.left() + wave.width() * frac,
                        wave.center().y
                            - crate::scene3d::camera::angle_delta(
                                self.stage.camera.azimuth_degrees(),
                                a.azimuth_degrees(),
                            ) / 180.
                                * wave.height()
                                * 0.45,
                    )
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(points, Stroke::new(1., theme::ACCENT)));
            ui.monospace(format!(
                "Az {:+.1}°   El {:+.1}°",
                camera.azimuth_degrees(),
                camera.elevation_degrees()
            ));
        });
    }
    #[allow(
        clippy::many_single_char_names,
        reason = "two clip endpoints and a horizontal screen coordinate"
    )]
    fn trim_timeline(&mut self, ui: &mut egui::Ui, c: &Config) {
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), 20.),
            egui::Sense::click_and_drag(),
        );
        let track = rect.shrink2(vec2(5., 5.));
        let total = self.total;
        let x = |s: u64| track.left() + track.width() * (s as f64 / total as f64) as f32;
        let t = self.timeline(c);
        let painter = ui.painter();
        painter.rect_filled(track, 0., theme::HOVER);
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(x(t.start), track.top()),
                egui::pos2(x(t.end), track.bottom()),
            ),
            0.,
            theme::ACCENT_SOFT,
        );
        let handle = ui.id().with("trim-handle");
        if let Some(p) = response.interact_pointer_pos() {
            if response.drag_started() {
                let nearest = if self.clip && (p.x - x(t.start)).abs() < 8. {
                    1u8
                } else if self.clip && (p.x - x(t.end)).abs() < 8. {
                    2
                } else {
                    0
                };
                ui.data_mut(|d| d.insert_temp(handle, nearest));
            }
            if response.clicked() || response.dragged() {
                self.playing = false;
                let sample = ((f64::from(((p.x - track.left()) / track.width()).clamp(0., 1.)))
                    * total as f64)
                    .round() as u64;
                match if response.clicked() {
                    0
                } else {
                    ui.data(|d| d.get_temp::<u8>(handle)).unwrap_or(0)
                } {
                    1 => self.bounds[0] = sample.min(self.bounds[1] - 1),
                    2 => self.bounds[1] = sample.max(self.bounds[0] + 1).min(total),
                    _ => {
                        self.frame = ((u128::from(sample.saturating_sub(t.start))
                            * u128::from(c.fps)
                            / u128::from(t.rate)) as u64)
                            .min(t.frame_count().saturating_sub(1));
                    }
                }
            }
        }
        for boundary in [t.start, t.end] {
            painter.vline(x(boundary), rect.y_range(), Stroke::new(3., theme::ACCENT));
        }
        painter.vline(
            x(t.sample(self.frame)),
            rect.y_range(),
            Stroke::new(1., theme::INK),
        );
        ui.add_enabled_ui(self.clip, |ui| {
            ui.horizontal(|ui| {
                let mut a = self.bounds[0] as f64 / f64::from(self.rate);
                let mut b = self.bounds[1] as f64 / f64::from(self.rate);
                ui.label("Start");
                if ui
                    .add(
                        egui::DragValue::new(&mut a)
                            .speed(0.01)
                            .max_decimals(6)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    self.bounds[0] =
                        ((a * f64::from(self.rate)).round() as u64).min(self.bounds[1] - 1);
                }
                ui.label("End");
                if ui
                    .add(
                        egui::DragValue::new(&mut b)
                            .speed(0.01)
                            .max_decimals(6)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    self.bounds[1] = ((b * f64::from(self.rate)).round() as u64)
                        .clamp(self.bounds[0] + 1, total);
                }
            })
        });
    }
    fn footer(&mut self, ui: &mut egui::Ui, c: &mut Config, gpu: &Gpu) {
        if let Some(job) = &self.job {
            let progress = job.progress.lock().unwrap().clone();
            if progress_controls(ui, progress.as_ref(), c.fps).clicked() {
                job.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let t = self.timeline(c);
        let seconds = (t.end - t.start) as f64 / f64::from(t.rate);
        let mbps = if c.prores {
            147.0 * f64::from(c.size[0]) * f64::from(c.size[1]) / 2_073_600. * f64::from(c.fps)
                / 30.
        } else {
            c.bitrate() as f64 / 1e6
        };
        let estimate = format!(
            "{} frames · ~{:.0} MB",
            t.frame_count(),
            (mbps + if c.sound { 1.0 } else { 0. }) * seconds / 8.
        );
        let editing = self.editing_pan.is_some();
        match idle_controls(
            ui,
            &self.path,
            &estimate,
            if editing {
                "Capture the edited camera angle before exporting."
            } else {
                &self.message
            },
            self.total > 0
                && gpu.supports(c.samples)
                && (self.lyrics.request.is_none() || self.stage.assets.is_some())
                && !editing,
            self.completed.as_deref(),
        ) {
            Some(FooterAction::Choose) => {
                let ext = if c.prores { "mov" } else { "mp4" };
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Video", &[ext])
                    .set_file_name(self.path.file_name().unwrap_or_default().to_string_lossy())
                    .set_directory(self.path.parent().unwrap_or(Path::new(".")))
                    .save_file()
                {
                    self.path = path.with_extension(ext);
                    if let Some(parent) = self.path.parent() {
                        parent.clone_into(&mut c.directory);
                    }
                }
            }
            Some(FooterAction::Start) => self.start(c, gpu),
            Some(FooterAction::Reveal(path)) => {
                if let Err(e) = opener::reveal(path) {
                    self.message = e.to_string();
                }
            }
            None => {}
        }
    }
    fn start(&mut self, c: &Config, gpu: &Gpu) {
        let replace = self.path.exists();
        if replace
            && rfd::MessageDialog::new()
                .set_title("Replace video?")
                .set_description(self.path.to_string_lossy())
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                != rfd::MessageDialogResult::Yes
        {
            return;
        }
        let request = export::Request {
            source: self.source.clone(),
            timeline: self.timeline(c),
            stage: self.stage.clone(),
            settings: c.clone(),
            audio: self.audio.clone(),
            output: self.path.clone(),
            replace,
            gpu: gpu.clone(),
        };
        let progress = Arc::new(Mutex::new(None));
        let sink = progress.clone();
        let stop = Arc::new(AtomicBool::default());
        let cancel = stop.clone();
        match thread::Builder::new()
            .name("video-export".into())
            .stack_size(8 << 20)
            .spawn(move || export::run(&request, &cancel, |p| *sink.lock().unwrap() = Some(p)))
        {
            Ok(handle) => {
                self.playing = false;
                self.completed = None;
                self.message.clear();
                self.job = Some(Job {
                    stop,
                    progress,
                    handle: Some(handle),
                    path: self.path.clone(),
                });
            }
            Err(e) => self.message = e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_export_offers_placement_and_credits_without_word_controls() {
        use crate::lyrics::{Assets, Mode, TrackArtwork};
        let stage = Stage {
            assets: Some(Arc::new(Assets {
                art: Some(Arc::new(TrackArtwork {
                    size: [1, 1],
                    rgba: vec![255; 4],
                })),
                ..Default::default()
            })),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut config = Config::default();
        for mode in [
            Mode::Off,
            Mode::Subtitles,
            Mode::Screen,
            Mode::Wall,
            Mode::Page,
        ] {
            config.lyrics.mode = mode;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                config.lyrics.controls(ui, stage.assets.as_deref());
                lyric_levels(ui, &mut config, &stage);
            });
            output.textures_delta.clear();
            let visible = |label| {
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
            };
            assert!(visible("Album display"));
            assert!(!visible("Translation") && !visible("Lyric highlight"));
            assert_eq!(visible("Cover white"), mode != Mode::Off);
            assert_eq!(visible("Credits white"), mode != Mode::Off);
            assert_eq!(stage.lyric_style(&config).mode, mode);
        }
    }

    #[test]
    fn missing_wall_art_restores_objects_and_their_hdr_headroom() {
        use crate::export::config::{Levels, REFERENCE_WHITE_NITS, Rolloff};
        use crate::lyrics::{Assets, LyricsDocument, Mode, Style, TrackArtwork};
        use eframe::egui_wgpu::hdr::{HDR_FORMAT, HdrTarget};

        let c = Config {
            hdr: true,
            meters: false,
            trails: false,
            lyrics: Style {
                mode: Mode::Subtitles,
                wall_cover: true,
                hide_objects: true,
                ..Default::default()
            },
            levels: Levels {
                sung: 80,
                objects: 600,
                rolloff: Rolloff::Hue,
                ..Default::default()
            },
            ..Default::default()
        };
        let surface = HdrState::Active(HdrTarget {
            format: HDR_FORMAT,
            sdr_white: 1.,
            headroom: 2.,
        });
        for with_art in [true, false] {
            let stage = Stage {
                assets: Some(Arc::new(Assets {
                    lyrics: LyricsDocument::parse(b"[00:00]song"),
                    art: with_art.then(|| {
                        Arc::new(TrackArtwork {
                            size: [1, 1],
                            rgba: vec![255; 4],
                        })
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            };
            let style = stage.lyric_style(&c);
            assert_eq!(style.mode, Mode::Subtitles);
            assert_eq!(style.hides_objects(), with_art);
            let expected = if with_art {
                1.
            } else {
                600. / REFERENCE_WHITE_NITS
            };
            assert!((preview_peak(&c, &stage) - expected).abs() < 0.001);
            let (label, _) = display_status(&c, &stage, surface).unwrap();
            assert_eq!(label.contains("1:1"), with_art);
            assert_eq!(label.contains("compressed"), !with_art);
        }
    }

    #[test]
    fn compressed_preview_status_fits_beside_the_heading() {
        use eframe::egui_wgpu::hdr::{HDR_FORMAT, HdrTarget};

        let ctx = egui::Context::default();
        theme::install(&ctx);
        let c = Config {
            hdr: true,
            ..Config::default()
        };
        let surface = HdrState::Active(HdrTarget {
            format: HDR_FORMAT,
            sdr_white: 1.0,
            headroom: 1.5,
        });
        // The preview gets 60% of the window minus the central panel margins.
        for width in [750., 900., 1170.] {
            let available = Rect::from_min_size(egui::Pos2::ZERO, vec2(width * 0.6 - 24., 40.));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(available),
                    ..Default::default()
                },
                |ui| preview_heading(ui, &c, &Stage::default(), surface),
            );
            let bounds = |needle: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                            Some(t.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let title = bounds("COMPOSITION PREVIEW");
            let warning = bounds("compressed");
            assert!(
                title.right() < warning.left() && available.contains_rect(warning),
                "{title:?}, {warning:?} at {width}"
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn export_results_fit_inside_the_footer() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let cancelled = crate::backend::offline::check_cancel(&AtomicBool::new(true)).unwrap_err();
        let destination = format!("{}object view.mp4", "导出目录/".repeat(40));
        let path = Path::new(&destination);
        let error = format!("Cannot save {destination}\nAccess denied");
        let estimate = "4600 frames · ~105 MB";
        for (size, density) in [
            (vec2(1170., 793.), 1.),
            (vec2(900., 620.), 1.25),
            (vec2(750., 517.), 2.),
        ] {
            for (message, completed) in [
                (cancelled.as_str(), None),
                ("Export complete", Some(path)),
                (error.as_str(), None),
            ] {
                let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut raw = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(density);
                let mut footer = Rect::NOTHING;
                let mut out = ctx.run_ui(raw, |root| {
                    footer_panel().show(root, |ui| {
                        footer = ui.max_rect().intersect(ui.clip_rect()).intersect(screen);
                        idle_controls(ui, path, estimate, message, true, completed);
                    });
                });
                out.textures_delta.clear();
                let label = |expected: &str| {
                    out.shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) if t.galley.text() == expected => {
                                let bounds = t.visual_bounding_rect();
                                assert!(
                                    footer.intersect(shape.clip_rect).contains_rect(bounds),
                                    "{expected} at {bounds:?} outside {footer:?} at {size:?}"
                                );
                                assert_eq!(t.galley.rows.len(), 1);
                                assert_eq!(
                                    t.galley.elided,
                                    expected == destination || expected == error
                                );
                                Some(bounds)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {expected} at {size:?}"))
                };
                assert!(label("Choose…").right() < label(&destination).left());
                assert!(label(estimate).right() < label(message).left());
                let mut actions = label("Export Video");
                if completed.is_some() {
                    actions |= label(if cfg!(windows) {
                        "Show in Explorer"
                    } else {
                        "Reveal in Finder"
                    });
                }
                assert!(label(message).right() < actions.left());
            }
        }
    }

    #[test]
    fn running_export_stop_button_fits_inside_the_footer() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let progress = export::Progress {
            stage: "hevc_videotoolbox".into(),
            frames: 4888,
            total: 16077,
            elapsed: 22.3,
        };
        for progress in [None, Some(&progress)] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 620.))),
                    ..Default::default()
                },
                |root| {
                    footer_panel().show(root, |ui| {
                        let bounds = ui.max_rect();
                        let stop = progress_controls(ui, progress, 60);
                        assert!(bounds.contains_rect(stop.rect));
                        assert!(ui.clip_rect().contains_rect(stop.interact_rect));
                    });
                },
            );
            out.textures_delta.clear();
        }
    }
}
