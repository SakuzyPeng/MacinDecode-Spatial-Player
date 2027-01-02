//! Native export controls. UI durations and positions are rounded only where they enter or leave the sample clock.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "egui coordinates, timer fractions and clamped GUI time inputs are floating point; actual media timing is integer"
)]
use super::{
    PlayerApp, pages, panel, settings_rows as rows,
    shell::{BOTTOM_BAND, TOP_BAND},
    theme, ui_kit,
};
use crate::{
    backend::{OutputSettings, SpatialBackendKind, offline::Timeline},
    decoder::{DecodePhase, DecoderController, PlaybackSource},
    export::{
        self,
        composition::{Composition, Stage, timecode},
        config::{AudioMode, Config, Motion},
        monitor::{PreviewRenderer, preview_peak, preview_samples},
        preview::Preview,
        render::Gpu,
    },
    i18n::tr,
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

mod inspector;
mod timeline;

struct PanEdit {
    endpoint: usize,
    original: Camera,
}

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
    editing_pan: Option<PanEdit>,
    tab: inspector::Tab,
    closing: bool,
    frame: u64,
    last: Instant,
    carry: f64,
    preview: Option<Preview>,
    preview_renderer: PreviewRenderer,
    path: PathBuf,
    job: Option<Job>,
    message: Notice,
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
        // Remember the choice for object sections. StageMix decides for each
        // block whether it already consists of discrete channels.
        let speakers = self.preferences.speakers_on_stage && audio.virtual_speakers().is_some();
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
            camera: cfg
                .base_camera
                .map_or_else(|| self.camera.settled(), Camera::from_state),
            figure: crate::scene3d::figure::Figure::default(),
            seated: self.listener_seated,
            fade_silent: self.fade_silent_objects,
            speakers,
            room,
            skin: self.skins.active.clone().map(Arc::new),
        };
        let stop = Arc::new(AtomicBool::default());
        let probe = (total == 0).then(|| probe_duration(&source, &stop));
        let (probe, message) = match probe.transpose() {
            Ok(probe) => (probe, Notice::None),
            Err(e) => (None, Notice::Error(e.to_string())),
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
            tab: inspector::Tab::Scene,
            closing: false,
            frame: 0,
            last: Instant::now(),
            carry: 0.,
            preview: None,
            preview_renderer: PreviewRenderer::default(),
            path,
            job: None,
            message,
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
                .with_title(tr::export_window_title(w.stage.title.as_str()))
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
                    self.camera.settled(),
                );
                !w.closing || w.job.is_some()
            },
        );
        if !open {
            self.export_window = None;
        }
    }
}

/// Reads the length of a source that the decoder has none for yet.
fn probe_duration(
    source: &PlaybackSource,
    stop: &Arc<AtomicBool>,
) -> std::io::Result<thread::JoinHandle<Result<u64, String>>> {
    let (source, stop) = (source.clone(), stop.clone());
    thread::Builder::new()
        .name("export-duration".into())
        .spawn(move || source_duration(&source, &stop))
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
    panel::slider(ui, label, egui::Slider::new(value, range).max_decimals(2));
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
                    tr::export_headroom_full(format!("{:.1}", target.headroom)),
                    BadgeTone::Success,
                )
            } else {
                (
                    tr::export_headroom_compressed(
                        format!("{:.1}", target.headroom),
                        format!("{needed:.1}"),
                    ),
                    BadgeTone::Warning,
                )
            }
        }
        HdrState::Pending => (tr::export_hdr_requesting(), BadgeTone::Neutral),
        HdrState::Unsupported | HdrState::Off => (tr::export_sdr_preview(), BadgeTone::Warning),
    })
}

/// The monitor and inspector share a toolbar. Report actual display
/// headroom separately from the format selected for the output file.
fn preview_heading(ui: &mut egui::Ui, c: &Config, stage: &Stage, surface: HdrState) {
    let band = rows::band(ui, TOP_BAND);
    let title = if stage.title.is_empty() {
        tr::export_composition().to_uppercase()
    } else {
        stage.title.clone()
    };
    let mut line = band.with_max_y(band.center().y + 2.);
    if let Some((status, tone)) = display_status(c, stage, surface) {
        let font = egui::FontId::proportional(11.);
        let width = ui
            .painter()
            .layout_no_wrap(status.clone(), font.clone(), theme::LABEL)
            .size()
            .x
            + 18.;
        let cell = line
            .with_min_x(line.right() - width.min(line.width() - 136.))
            .shrink2(vec2(4., 3.));
        let (fill, ink) = match tone {
            ui_kit::BadgeTone::Warning => (ui_kit::WARNING_SOFT, theme::WARNING),
            ui_kit::BadgeTone::Success => (ui_kit::SUCCESS_SOFT, ui_kit::SUCCESS_TEXT),
            _ => (theme::SIDE, theme::LABEL),
        };
        ui.painter().rect_filled(cell, 0., fill);
        super::shell::text(
            ui.painter(),
            cell.left_center() + vec2(5., 0.),
            cell.width() - 10.,
            &status,
            font,
            ink,
        );
        ui.interact(cell, ui.id().with("display-headroom"), egui::Sense::hover())
            .on_hover_text(status);
        line.max.x = cell.left() - 4.;
    }
    super::shell::text(
        ui.painter(),
        line.left_center() + vec2(14., 1.),
        line.width() - 22.,
        &title,
        egui::FontId::proportional(13.5),
        theme::TEXT,
    );
    ui.interact(line, ui.id().with("preview-title"), egui::Sense::hover())
        .on_hover_text(title);
    let spec = output_summary(c);
    let hint = if stage.lyric_style(c).mode == crate::lyrics::Mode::Page {
        tr::export_lyrics_page()
    } else {
        tr::export_orbit_hint()
    };
    let cell = band.with_min_y(line.bottom());
    super::shell::text(
        ui.painter(),
        cell.left_center() + vec2(14., -2.),
        cell.width() - 28.,
        &spec,
        egui::FontId::proportional(11.),
        theme::LABEL,
    );
    ui.interact(cell, ui.id().with("output-spec"), egui::Sense::hover())
        .on_hover_text(format!("{spec}\n{hint}"));
}

fn picture_rect(space: Rect, [width, height]: [u32; 2]) -> Rect {
    let aspect = width as f32 / height as f32;
    let w = space.width().min(space.height() * aspect);
    Rect::from_center_size(space.center(), vec2(w, w / aspect))
}

fn output_summary(c: &Config) -> String {
    let codec = if c.prores { "ProRes 422" } else { "HEVC 10" };
    let color = match (c.hdr, c.prores) {
        (false, _) => "SDR Rec.709",
        (true, true) => "HDR HLG",
        (true, false) => "DV 8.4 HLG",
    };
    let peak = if c.hdr && !c.prores {
        format!(" · {} nit", c.peak)
    } else {
        String::new()
    };
    format!(
        "{} × {} · {} fps · {codec} · {color}{peak}",
        c.size[0], c.size[1], c.fps
    )
}

fn preview_camera_input(ui: &egui::Ui, rect: Rect, camera: &mut Camera) {
    let response = ui.interact(rect, ui.id().with("camera-drag"), egui::Sense::drag());
    if response.dragged() {
        let d = response.drag_motion();
        if let Some(pose) = camera.listener_pose() {
            camera.look(super::head_puck::turn(
                pose,
                camera.listener_turn(d, rect.size()),
            ));
        } else {
            camera.orbit([d.x, d.y]);
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            camera.zoom(-scroll);
        }
    }
}

/// The Paper row's presets, in nits.
const PAPER_PRESETS: [(u32, &str); 4] = [(80, "80"), (100, "100"), (120, "120"), (203, "203")];

/// The swatch, calibrated slider and readout share the same columns
/// for every element. Values above the current peak remain stored.
fn level_row(
    ui: &mut egui::Ui,
    (fill, line): (egui::Color32, egui::Color32),
    name: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    linked: Option<&mut bool>,
) {
    let top = *range.end();
    let mut shown = (*value).min(top);
    let band = panel::line(ui);
    let [label, body] = rows::cut(ui, band, panel::label_width(band.width()));
    let swatch = Rect::from_center_size(label.left_center() + vec2(12., 0.), vec2(10., 10.));
    ui.painter().rect(
        swatch,
        0.,
        fill,
        Stroke::new(1., line),
        egui::StrokeKind::Inside,
    );
    rows::text(ui, label.with_min_x(swatch.right()), name, theme::TEXT);
    let [rail, readout] = rows::tail(ui, body, 82.);
    let mut value_cell = readout;
    let mut enabled = true;
    if let Some(link) = linked {
        let button = readout.with_min_y(readout.center().y);
        if rows::action(
            ui,
            button,
            &tr::export_link(),
            rows::Style::Choice(*link),
            true,
        )
        .on_hover_text(tr::export_link_hint())
        .clicked()
        {
            *link = !*link;
        }
        enabled = !*link;
        value_cell.max.y = button.top();
    } else if *value > top {
        value_cell.max.y = readout.center().y;
        rows::text(
            ui,
            readout.with_min_y(value_cell.bottom()),
            &tr::export_capped(*value),
            theme::WARNING,
        )
        .on_hover_text(tr::export_capped_hint());
    }
    rows::reading(ui, value_cell, &format!("{shown} nit"));
    panel::inline(ui, rail.shrink2(vec2(9., 0.)), |ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        let slider = egui::Slider::new(&mut shown, range).show_value(false);
        if ui.add_enabled(enabled, ui_kit::slider(slider)).changed() {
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
            tr::export_lyric_white()
        } else {
            tr::export_credits_white()
        };
        level_row(ui, paper, &label, &mut l.lyrics, PAPER_NITS, None);
    }
    if style.cover_on_stage() || (c.cover_badge && !style.mode.full()) {
        level_row(
            ui,
            paper,
            &tr::export_cover_white(),
            &mut l.artwork,
            PAPER_NITS,
            None,
        );
    }
    if style.mode == crate::lyrics::Mode::Off || !stage.has_lyrics() {
        return;
    }
    level_row(
        ui,
        (theme::ACCENT, theme::INK),
        &tr::export_lyric_highlight(),
        &mut l.sung,
        HIGHLIGHT_FLOOR_NITS..=c.peak,
        None,
    );
}

/// Per-element HDR papers and highlight ceilings.
fn hdr_levels(ui: &mut egui::Ui, c: &mut Config, stage: &Stage) {
    use export::config::{HIGHLIGHT_FLOOR_NITS, PAPER_NITS, Rolloff};
    let peak = c.peak;
    let paper = (theme::SURFACE, theme::MUTED);
    let l = &mut c.levels;
    level_row(
        ui,
        paper,
        &tr::export_stage_paper(),
        &mut l.stage,
        PAPER_NITS,
        None,
    );
    if l.linked {
        l.panel = l.stage;
    }
    let linked = &mut l.linked;
    level_row(
        ui,
        paper,
        &tr::export_meter_panel(),
        &mut l.panel,
        PAPER_NITS,
        Some(linked),
    );
    if l.linked {
        l.panel = l.stage;
    }
    lyric_levels(ui, c, stage);
    let highlight = HIGHLIGHT_FLOOR_NITS..=peak;
    let l = &mut c.levels;
    for (label, swatch, value) in [
        (
            tr::export_objects_peak(),
            (theme::ACCENT, theme::INK),
            &mut l.objects,
        ),
        (
            tr::export_trails_peak(),
            (egui::Color32::from_rgb(220, 181, 146), theme::MUTED),
            &mut l.trails,
        ),
        (
            tr::export_meter_tips(),
            (theme::WARNING, theme::INK),
            &mut l.tips,
        ),
    ] {
        level_row(ui, swatch, &label, value, highlight.clone(), None);
    }
    panel::choices(
        ui,
        &tr::export_rolloff(),
        &mut l.rolloff,
        &[
            (Rolloff::Hue, tr::export_rolloff_hue()),
            (Rolloff::Luminance, tr::export_rolloff_luminance()),
        ],
    );
    inspector::note(
        ui,
        &match l.rolloff {
            Rolloff::Hue => tr::export_rolloff_hue_note(),
            Rolloff::Luminance => tr::export_rolloff_luminance_note(),
        },
    );
}

/// What the footer reports. An error is the export's or a worker's own text and
/// stays as sent; the window's own notices are worded when drawn.
#[derive(Default)]
enum Notice {
    #[default]
    None,
    Error(String),
    Complete,
    Applied(fn() -> String),
    MovLossless,
}

impl Notice {
    fn is_empty(&self) -> bool {
        matches!(self, Self::None)
    }

    fn text(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Error(error) => error.clone(),
            Self::Complete => tr::export_complete(),
            Self::Applied(preset) => tr::export_preset_applied(preset()),
            Self::MovLossless => tr::export_mov_lossless(),
        }
    }
}

/// An export stage in the interface language. The encoder thread names its
/// stages in English, which stay its keys; an encoder's own name shows as it is.
fn stage_name(stage: &str) -> String {
    match stage {
        "Measuring Dolby Vision and stereo loudness" => tr::export_stage_measuring_both(),
        "Measuring Dolby Vision" => tr::export_stage_measuring_dv(),
        "Measuring stereo loudness" => tr::export_stage_measuring_loudness(),
        "Preparing encoder" => tr::export_stage_encoder(),
        "Preparing clip history" => tr::export_stage_clip_history(),
        "Finalizing" => tr::export_stage_finalizing(),
        "Muxing original audio" => tr::export_stage_muxing(),
        "Complete" => tr::export_stage_complete(),
        other => other.to_owned(),
    }
}

pub(super) fn footer_panel() -> egui::Panel {
    egui::Panel::bottom("export-actions")
        .exact_size(BOTTOM_BAND)
        .resizable(false)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(theme::SURFACE))
}

enum FooterAction<'a> {
    Choose,
    Start,
    Reveal(&'a Path),
}

fn confirm_replace(show: impl FnOnce(rfd::MessageButtons) -> rfd::MessageDialogResult) -> bool {
    // rfd returns the displayed label for either custom button, including Cancel.
    let replace = tr::export_replace_action();
    let buttons = rfd::MessageButtons::OkCancelCustom(replace.clone(), tr::export_cancel());
    show(buttons) == rfd::MessageDialogResult::Custom(replace)
}

fn export_estimate(t: Timeline, c: &Config, audio_mode: AudioMode) -> String {
    let seconds = (t.end - t.start) as f64 / f64::from(t.rate);
    let mbps = if c.prores {
        147.0 * f64::from(c.size[0]) * f64::from(c.size[1]) / 2_073_600. * f64::from(c.fps) / 30.
    } else {
        c.bitrate() as f64 / 1e6
    };
    let estimate = tr::export_estimate(
        timeline::elapsed(seconds),
        t.frame_count(),
        format!(
            "{:.0}",
            (mbps + if audio_mode.binaural() { 1.0 } else { 0. }) * seconds / 8.
        ),
    );
    if audio_mode.original() {
        format!("{estimate} {}", tr::export_plus_original())
    } else if audio_mode != c.audio_mode {
        format!("{estimate} · {}", tr::export_binaural_only())
    } else {
        estimate
    }
}

fn action_rows(ui: &egui::Ui) -> [Rect; 2] {
    let area = ui.max_rect();
    let rows = area.with_min_y(area.top() + 1.);
    pages::hline(
        ui.painter(),
        area.left(),
        area.right(),
        rows.top(),
        theme::RULE,
    );
    pages::hline(
        ui.painter(),
        area.left(),
        area.right(),
        rows.center().y,
        theme::RULE_SOFT,
    );
    [
        rows.with_max_y(rows.center().y),
        rows.with_min_y(rows.center().y),
    ]
}

fn path_row(ui: &mut egui::Ui, cell: Rect, path: &Path) {
    let [label, value] = rows::cut(ui, cell, 104.);
    rows::text(ui, label, &tr::export_file(), theme::LABEL);
    let path = path.to_string_lossy();
    super::shell::text(
        ui.painter(),
        value.left_center() + vec2(12., 0.),
        value.width() - 24.,
        &path,
        egui::FontId::proportional(12.),
        theme::TEXT,
    );
    ui.interact(value, ui.id().with("export-path"), egui::Sense::hover())
        .on_hover_text(path.as_ref());
}

fn idle_controls<'a>(
    ui: &mut egui::Ui,
    path: &Path,
    estimate: &str,
    message: &str,
    can_export: bool,
    completed: Option<&'a Path>,
) -> Option<FooterAction<'a>> {
    let [path_line, summary] = action_rows(ui);
    let [mut file, choose] = rows::tail(ui, path_line, 148.);
    let [body, start] = rows::tail(ui, summary, 148.);
    let mut action = None;
    if pages::button(
        ui,
        choose.shrink2(vec2(10., 8.)),
        &tr::export_choose(),
        false,
        true,
    )
    .clicked()
    {
        action = Some(FooterAction::Choose);
    }
    if let Some(saved) = completed {
        let [short, reveal] = rows::tail(ui, file, 156.);
        file = short;
        let label = if cfg!(windows) {
            tr::export_show_in_explorer()
        } else {
            tr::export_reveal_in_finder()
        };
        if pages::button(ui, reveal.shrink2(vec2(10., 8.)), &label, false, true)
            .on_hover_text(saved.display().to_string())
            .clicked()
        {
            action = Some(FooterAction::Reveal(saved));
        }
    }
    path_row(ui, file, path);
    if pages::button(
        ui,
        start.shrink2(vec2(10., 8.)),
        &tr::export_video(),
        true,
        can_export,
    )
    .clicked()
    {
        action = Some(FooterAction::Start);
    }
    let font = egui::FontId::monospace(11.5);
    let width = ui
        .painter()
        .layout_no_wrap(estimate.to_owned(), font.clone(), theme::TEXT)
        .size()
        .x
        + 28.;
    let [facts, status] = rows::cut(ui, body, width.min(body.width() - 150.));
    super::shell::text(
        ui.painter(),
        facts.left_center() + vec2(12., 0.),
        facts.width() - 20.,
        estimate,
        font,
        theme::TEXT,
    );
    ui.interact(facts, ui.id().with("export-estimate"), egui::Sense::hover())
        .on_hover_text(estimate);
    if !message.is_empty() {
        panel::inline(ui, status.shrink2(vec2(10., 0.)), |ui| {
            ui.add(egui::Label::new(RichText::new(message).size(11.5)).truncate())
                .on_hover_text(message);
        });
    }
    action
}

fn progress_controls(
    ui: &mut egui::Ui,
    path: &Path,
    progress: Option<&export::Progress>,
    fps: u32,
) -> egui::Response {
    let [file, summary] = action_rows(ui);
    path_row(ui, file, path);
    let [body, stop] = rows::tail(ui, summary, 148.);
    if let Some(p) = progress {
        let fraction = (p.frames as f64 / p.total.max(1) as f64).min(1.) as f32;
        let mut rail = body;
        if p.elapsed > 0. && p.frames > 0 {
            let speed = tr::export_speed(
                format!(
                    "{:.0}",
                    p.elapsed * p.total.saturating_sub(p.frames) as f64 / p.frames as f64
                ),
                format!("{:.2}", p.frames as f64 / p.elapsed / f64::from(fps)),
            );
            let [left, rate] = rows::tail(ui, body, 224.);
            rows::text(ui, rate, &speed, theme::LABEL);
            rail = left;
        }
        let bar = rail.shrink2(vec2(12., 8.));
        ui.painter().rect_filled(bar, 0., theme::STAGE);
        let done = bar.with_max_x(bar.left() + bar.width() * fraction);
        ui.painter().rect_filled(done, 0., theme::ACCENT_SOFT);
        ui.painter()
            .rect_filled(done.with_min_y(bar.bottom() - 2.), 0., theme::ACCENT);
        rows::text(
            ui,
            bar,
            &tr::export_progress(p.frames, stage_name(&p.stage), p.total),
            theme::TEXT,
        );
    } else {
        rows::text(ui, body, &tr::export_preparing(), theme::LABEL);
    }
    rows::action(ui, stop, &tr::export_stop(), rows::Style::Danger, true)
}

impl Window {
    #[cfg(test)]
    pub(super) fn shows_speakers(&self) -> bool {
        self.stage.speakers
    }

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
                Err(e) => self.message = Notice::Error(e),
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
                    self.message = Notice::Complete;
                }
                Err(e) => self.message = Notice::Error(e),
            }
        }
        if self.stage.assets.is_none()
            && let Some(assets) = self.lyrics.get()
        {
            self.stage.assets = Some(assets.clone());
            c.lyrics = self.stage.lyric_style(c);
        }
        self.shortcuts(root.ctx(), c);
        footer_panel().show(root, |ui| self.footer(ui, c, gpu));
        let previous = self.timeline(c);
        self.settings_panel(root, c, |samples| gpu.supports(samples), live_camera);
        self.retime(previous, c);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::BACKGROUND))
            .show(root, |ui| self.canvas(ui, c, gpu, hdr));
        if self.editing_pan.is_none() {
            c.base_camera = Some(self.stage.camera.state());
        }
        if let Some(delay) = self.repaint_delay() {
            root.ctx().request_repaint_after(delay);
        }
    }

    fn repaint_delay(&self) -> Option<Duration> {
        // Autoplay is requested before the duration is known. A failed probe
        // leaves no preview to advance and no worker to poll.
        if self.playing && self.total > 0 {
            Some(Duration::from_millis(16))
        } else if self.preview.is_some() || self.job.is_some() || self.probe.is_some() {
            Some(Duration::from_millis(100))
        } else {
            None
        }
    }

    fn preview_matches(&self, t: Timeline) -> bool {
        self.preview.as_ref().is_some_and(|p| {
            p.timeline.start == t.start && p.timeline.end == t.end && p.timeline.fps == t.fps
        })
    }

    fn advance_preview(&mut self, t: Timeline) {
        let now = Instant::now();
        let delta = (now - self.last).as_secs_f64();
        self.last = now;
        if self.playing
            && self.preview_matches(t)
            && self.preview.as_ref().is_some_and(|p| p.picture().is_some())
        {
            self.carry += delta.min(0.25) * f64::from(t.fps);
            self.frame = (self.frame + self.carry as u64) % t.frame_count().max(1);
            self.carry = self.carry.fract();
        }
    }

    fn pan_banner(&mut self, ui: &mut egui::Ui, c: &mut Config) {
        let Some(edit) = &self.editing_pan else {
            return;
        };
        let point = if edit.endpoint == 0 {
            tr::export_pan_start()
        } else {
            tr::export_pan_end()
        };
        let camera = self.stage.camera;
        egui::Frame::NONE
            .fill(theme::ACCENT_SOFT)
            .stroke(Stroke::new(1., theme::ACCENT))
            .inner_margin(5.)
            .show(ui, |ui| {
                ui_kit::horizontal_controls(ui, |ui| {
                    ui.strong(point);
                    ui.monospace(format!(
                        "Az {:+.0}° / El {:+.0}°",
                        camera.azimuth_degrees(),
                        camera.elevation_degrees()
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui_kit::secondary_button(ui, &tr::export_cancel())
                            .on_hover_text(tr::export_discard_angle())
                            .clicked()
                        {
                            self.finish_pan(c, false);
                        }
                        if ui_kit::primary_button(ui, &tr::export_use_angle()).clicked() {
                            self.finish_pan(c, true);
                        }
                    });
                });
            });
    }

    fn preview_layout(
        &mut self,
        ui: &mut egui::Ui,
        c: &mut Config,
        surface: HdrState,
    ) -> Option<(Rect, bool)> {
        ui_kit::compact_controls(ui);
        preview_heading(ui, c, &self.stage, surface);
        let page = self.stage.lyric_style(c).mode == crate::lyrics::Mode::Page;

        if self.total == 0 {
            ui.label(if self.probe.is_some() {
                tr::export_reading_duration()
            } else {
                tr::export_duration_unavailable()
            });
            return None;
        }
        self.pan_banner(ui, c);
        self.advance_preview(self.timeline(c));
        let height = (ui.available_height() - timeline::height(ui.available_width())).max(64.);
        let (monitor, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let trimming = self.transport(ui, c, page);
        let rect = picture_rect(monitor.shrink(7.), c.size);
        ui.painter().rect(
            monitor,
            0.,
            theme::STAGE,
            Stroke::new(1., ui_kit::BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        if !page && self.job.is_none() {
            preview_camera_input(ui, rect, &mut self.stage.camera);
        }
        Some((rect, trimming))
    }

    fn canvas(&mut self, ui: &mut egui::Ui, c: &mut Config, gpu: &Gpu, hdr: &HdrSurfaces) {
        let viewport = ui.ctx().viewport_id();
        let surface = hdr.state(viewport);
        let samples = if c.hdr || matches!(surface, HdrState::Active(_)) {
            preview_samples(c.samples, |n| gpu.supports(n))
        } else {
            None
        };
        hdr.request(viewport, c.hdr && samples.is_some());
        let Some((rect, trimming)) = self.preview_layout(ui, c, hdr.state(viewport)) else {
            return;
        };
        let t = self.timeline(c);
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0., theme::BACKGROUND);
        if !trimming && !self.preview_matches(t) {
            self.preview = None;
            self.carry = 0.;
            let speakers = self.stage.speakers.then(|| self.audio.clone());
            match Preview::new(self.source.clone(), t, speakers) {
                Ok(p) => self.preview = Some(p),
                Err(e) => {
                    self.message = Notice::Error(e);
                    return;
                }
            }
        }
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        if !trimming {
            preview.seek(self.frame);
        }
        let frame = preview.picture();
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
                timeline: preview.timeline,
                index,
            };
            self.preview_renderer
                .paint(&painter, rect, &picture, gpu, surface, samples);
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                preview.error().unwrap_or_else(tr::export_preparing_preview),
                egui::FontId::proportional(13.),
                theme::MUTED,
            );
        }
        painter.rect_stroke(
            rect,
            0.,
            if self.editing_pan.is_some() {
                Stroke::new(2., theme::ACCENT)
            } else {
                Stroke::new(1., theme::BORDER)
            },
            egui::StrokeKind::Inside,
        );
    }

    fn footer(&mut self, ui: &mut egui::Ui, c: &mut Config, gpu: &Gpu) {
        if let Some(job) = &self.job {
            let progress = job.progress.lock().unwrap().clone();
            if progress_controls(ui, &job.path, progress.as_ref(), c.fps).clicked() {
                job.stop.store(true, Ordering::Relaxed);
            }
            return;
        }
        let t = self.timeline(c);
        let audio_mode = self.audio_mode(c);
        let estimate = export_estimate(t, c, audio_mode);
        let editing = self.editing_pan.is_some();
        let supported = gpu.supports(c.samples);
        let ready = self.total > 0
            && supported
            && (self.lyrics.request.is_none() || self.stage.assets.is_some())
            && !editing;
        let message = if editing {
            tr::export_confirm_angle()
        } else if !supported {
            tr::export_unsupported_msaa()
        } else if audio_mode != c.audio_mode && self.message.is_empty() {
            tr::export_original_needs_full()
        } else if ready && self.message.is_empty() {
            tr::phase_ready()
        } else {
            self.message.text()
        };
        match idle_controls(
            ui,
            &self.path,
            &estimate,
            &message,
            ready,
            self.completed.as_deref(),
        ) {
            Some(FooterAction::Choose) => {
                let ext = if c.prores { "mov" } else { "mp4" };
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(tr::export_video_filter(), &[ext])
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
                    self.message = Notice::Error(e.to_string());
                }
            }
            None => {}
        }
    }
    fn start(&mut self, c: &Config, gpu: &Gpu) {
        let replace = self.path.exists();
        if replace {
            let dialog = rfd::MessageDialog::new()
                .set_title(tr::export_replace())
                .set_description(self.path.to_string_lossy());
            if !confirm_replace(|buttons| dialog.set_buttons(buttons).show()) {
                return;
            }
        }
        let request = export::Request {
            full_length: (!self.clip).then_some(self.total),
            source: self.source.clone(),
            timeline: self.timeline(c),
            stage: self.stage.clone(),
            settings: Config {
                audio_mode: self.audio_mode(c),
                ..c.clone()
            },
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
                self.message = Notice::None;
                self.job = Some(Job {
                    stop,
                    progress,
                    handle: Some(handle),
                    path: self.path.clone(),
                });
            }
            Err(e) => self.message = Notice::Error(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn window() -> Window {
        Window {
            source: PlaybackSource::Demo,
            lyrics: crate::lyrics::Loader::default(),
            stage: Stage::default(),
            audio: OutputSettings::default(),
            rate: 44_100,
            total: 44_100 * 42,
            bounds: [0, 44_100 * 42],
            clip: false,
            playing: false,
            editing_pan: None,
            tab: inspector::Tab::Scene,
            closing: false,
            frame: 0,
            last: Instant::now(),
            carry: 0.,
            preview: None,
            preview_renderer: PreviewRenderer::default(),
            path: "test.mp4".into(),
            job: None,
            message: Notice::None,
            completed: None,
            probe: None,
            probe_stop: Arc::default(),
        }
    }

    #[test]
    fn autoplay_stops_requesting_frames_when_duration_is_unavailable() {
        let mut w = window();
        w.playing = true;
        assert_eq!(w.repaint_delay(), Some(Duration::from_millis(16)));
        w.total = 0;
        w.bounds = [0, 0];
        w.message = Notice::Error("Cannot start duration probe".into());
        assert_eq!(w.repaint_delay(), None);
    }

    #[test]
    fn only_the_localized_replace_button_confirms_an_overwrite() {
        use crate::i18n::{Language, with_language};
        use rfd::{MessageButtons, MessageDialogResult};

        for (language, replace, cancel) in [
            (Language::English, "Replace", "Cancel"),
            (Language::SimplifiedChinese, "替换", "取消"),
        ] {
            with_language(language, || {
                assert!(confirm_replace(|buttons| {
                    let MessageButtons::OkCancelCustom(ok, back) = buttons else {
                        panic!("expected localized replacement buttons");
                    };
                    assert_eq!(ok, replace);
                    assert_eq!(back, cancel);
                    MessageDialogResult::Custom(ok)
                }));
                assert!(!confirm_replace(|_| MessageDialogResult::Custom(
                    cancel.into()
                )));
                assert!(!confirm_replace(|_| MessageDialogResult::Cancel));
            });
        }
    }

    #[test]
    fn album_export_offers_placement_and_credits_without_word_controls() {
        use crate::i18n::{Language, with_language};

        for (language, label) in [
            (Language::English, "Credits white"),
            (Language::SimplifiedChinese, "曲目信息白"),
        ] {
            with_language(language, || check_album_controls(label));
        }
    }

    fn check_album_controls(credits_white: &str) {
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
        theme::install(&ctx);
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
            let visible = |label: &str| {
                output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
            };
            assert!(visible(&tr::lyrics_album_display()));
            assert!(!visible(&tr::lyrics_translation()) && !visible(&tr::export_lyric_highlight()));
            assert_eq!(visible(&tr::export_cover_white()), mode != Mode::Off);
            assert_eq!(visible(credits_white), mode != Mode::Off);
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
            let available =
                Rect::from_min_size(egui::Pos2::ZERO, vec2(width * 0.6 - 24., TOP_BAND));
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
    fn monitor_inspector_and_path_share_the_same_bands_and_columns() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut window = window();
        window.stage.title = "An unusually long title and additional recording credits ".repeat(6);
        let mut config = Config {
            hdr: true,
            ..Config::default()
        };
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                for (width, height, scale) in [
                    (750., 517., 2.),
                    (900., 620., 1.25),
                    (1170., 780., 1.),
                    (1410., 860., 1.5),
                ] {
                    let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height));
                    let mut input = egui::RawInput {
                        screen_rect: Some(rect),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let mut output = ctx.run_ui(input, |ui| {
                        footer_panel().show(ui, |ui| {
                            assert!((ui.max_rect().height() - BOTTOM_BAND).abs() < 0.1);
                            idle_controls(ui, &window.path, "100 frames", "", true, None);
                        });
                        window.settings_panel(ui, &mut config, |_| true, Camera::default());
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ui, |ui| {
                                window
                                    .preview_layout(ui, &mut config, HdrState::Unsupported)
                                    .unwrap();
                            });
                    });
                    output.textures_delta.clear();
                    let edges = |y: f32| {
                        output.shapes.iter().filter(|s|matches!(&s.shape,
                        egui::Shape::LineSegment{points:[a,b],..} if (a.y-y).abs()<0.1 && (b.y-y).abs()<0.1 && b.x-a.x>200.)).count()
                    };
                    assert!(edges(TOP_BAND - 0.5) >= 2);
                    assert!(edges(height - BOTTOM_BAND + 0.5) >= 1);
                    assert!(edges(height - 46.5) >= 1);
                    for name in [
                        tr::export_tab_scene(),
                        tr::export_tab_color(),
                        tr::export_tab_output(),
                        tr::export_settings(),
                        tr::export_file(),
                        tr::export_video(),
                    ] {
                        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                            if t.galley.text()==name && !t.galley.elided && s.clip_rect.expand(1.).contains_rect(t.visual_bounding_rect()))),
                            "{name} at {width}×{height} {scale}x");
                    }
                }
            });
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
        let config = Config {
            prores: true,
            size: [3840, 2160],
            audio_mode: AudioMode::Dual,
            ..Config::default()
        };
        let timeline = Timeline {
            start: 0,
            end: 48_000 * 3600 + 32_000,
            rate: 48_000,
            fps: config.fps,
        };
        let estimate = export_estimate(timeline, &config, config.audio_mode);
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
                        idle_controls(ui, path, &estimate, message, true, completed);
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
                                    expected == destination || expected == error,
                                    "unexpected truncation for {expected} at {size:?}"
                                );
                                Some(bounds)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {expected} at {size:?}"))
                };
                assert!(label(&destination).right() < label("Choose…").left());
                assert!(label(&estimate).right() < label(message).left());
                assert!(label(message).right() < label("Export Video").left());
                if completed.is_some() {
                    let reveal = label(if cfg!(windows) {
                        "Show in Explorer"
                    } else {
                        "Reveal in Finder"
                    });
                    assert!(label(&destination).right() < reveal.left());
                }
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
                        let stop = progress_controls(ui, Path::new("test.mp4"), progress, 60);
                        assert!(bounds.contains_rect(stop.rect));
                        assert!(ui.clip_rect().contains_rect(stop.interact_rect));
                    });
                },
            );
            out.textures_delta.clear();
        }
    }
}
