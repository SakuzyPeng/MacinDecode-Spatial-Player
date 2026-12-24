//! UI issues explicit commands; opening this panel never accesses hardware.
use super::configuration::Settings;
use super::service::{Command, Phase, Service, View, configuration};
use super::{Device, Preferences, Transport, mounting};
use crate::app::settings_form::{self as form, Button, Cell, Cells, Level, Setting};
use crate::app::{HeadConsole, dialog};
use crate::head_tracking::{HeadSnapshot, Quaternion};
use crate::i18n::tr;
use crate::{theme, ui_kit};
use eframe::egui;
use posebridge_core as pb;
use std::time::{Duration, Instant};

/// How long one motion of the mounting check is watched for. Long enough to
/// look up and come back without hurrying, short enough not to be a pose.
const CAPTURE: Duration = Duration::from_secs(4);

/// Calibration belongs to one device configuration and acquisition/reference
/// epoch. A connection can change while looking at another page.
#[derive(Clone, PartialEq, Eq)]
struct CheckSource {
    request: u64,
    device: Device,
    stream: (u64, u64, u64),
}
impl CheckSource {
    fn current(
        head: &HeadSnapshot,
        prefs: &Preferences,
        view: &View,
        enabled: bool,
    ) -> Option<Self> {
        if !enabled
            || view.phase != Phase::Tracking
            || head.status != crate::head_tracking::HeadStatus::BridgeActive
        {
            return None;
        }
        let device = view.device.as_ref()?;
        // Applying a suggestion changes preferences before the running
        // connection adopts them. No new check may mix those two mappings.
        if device != &prefs.device {
            return None;
        }
        let source = &view.snapshot.as_ref()?.descriptor;
        Some(Self {
            request: view.request,
            device: device.clone(),
            stream: (
                source.instance_id,
                source.session_id,
                source.reference_epoch,
            ),
        })
    }
}

/// A mounting check in progress.
#[derive(Default)]
struct Check {
    source: Option<CheckSource>,
    calibration: mounting::Calibration,
    /// The motion being captured, the pose it began from, and when it ends.
    capturing: Option<(mounting::Motion, Quaternion, Instant)>,
    /// The largest turn seen so far in this capture. A motion returns to where
    /// it started, so the end pose says nothing and the peak says everything.
    peak: Option<mounting::Observation>,
    /// What each motion came out as, so a wrong mounting can be shown as what
    /// happened rather than only as a verdict.
    results: [Option<mounting::Observation>; 3],
    /// Why the last motion was not counted, until the next one starts. Worded
    /// when drawn, so it follows the interface language.
    refused: Option<fn() -> String>,
}
impl Check {
    fn start(&mut self, motion: mounting::Motion, pose: Quaternion) {
        if self.source.is_none() || self.capturing.is_some() {
            return;
        }
        self.calibration.clear_motion(motion);
        self.results[motion.axis()] = None;
        self.capturing = Some((motion, pose, Instant::now() + CAPTURE));
        self.peak = None;
        self.refused = None;
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Tracking,
    Device,
    Maintenance,
    Magnetic,
    Diagnostics,
}
#[allow(
    clippy::struct_excessive_bools,
    reason = "stream preparation and quit guards are independent state"
)]
pub struct Panel {
    tab: Tab,
    draft: Settings,
    baseline: Option<Settings>,
    settings_device: Option<(Transport, String)>,
    prepare_stream: bool,
    prepare_request: Option<u64>,
    confirmation: Option<(Device, pb::DeviceCommand)>,
    check: Check,
    /// The calibration instruction on screen, held against flicker.
    instruction: calibration::Instruction,
    error: Option<String>,
    observation: Option<(String, Option<u64>)>,
    closing: bool,
    allow_close: bool,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            tab: Tab::Tracking,
            draft: Settings::default(),
            baseline: None,
            settings_device: None,
            prepare_stream: false,
            prepare_request: None,
            confirmation: None,
            check: Check::default(),
            instruction: calibration::Instruction::default(),
            error: None,
            observation: None,
            closing: false,
            allow_close: false,
        }
    }
}
impl Panel {
    fn send(&mut self, service: &Service, command: Command) {
        self.error = service.send(command).err();
    }
    /// The sensor beside the listener's preview, and its tools below. The
    /// settings page owns scrolling, the preview and its camera.
    pub fn draw_inline(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        head: &HeadSnapshot,
        service: &Service,
        console: Option<HeadConsole>,
    ) {
        let view = service.view();
        let enabled = console.is_some();
        let (sensor, mut cells, preview) = if let Some(console) = console {
            (console.sensor, console.rows, console.preview)
        } else {
            form::remark(ui, &tr::head_bridge_output(), theme::LABEL);
            let top = ui.cursor();
            let mut cells = form::many(ui, 5);
            form::end_group(ui);
            (cells.next(), cells, top)
        };
        self.connection(ui, sensor, prefs, service, &view, enabled);
        self.device_choice(ui, cells.next(), prefs, &view);
        self.sync_settings(prefs, &view);
        self.advance_check(head, prefs, &view, enabled);
        tracking(ui, &mut cells, prefs, service);
        let row = form::row(ui);
        let tabs = [
            (Tab::Tracking, tr::pb_mounting_check()),
            (Tab::Device, tr::pb_tab_device()),
            (Tab::Maintenance, tr::pb_tab_maintenance()),
            (Tab::Magnetic, tr::pb_tab_magnetic()),
            (Tab::Diagnostics, tr::pb_tab_diagnostics()),
        ];
        let area = row.wide();
        Setting::new(&tr::pb_tools(), "").before(ui, row, area.left());
        let id = ui.id().with("posebridge-tabs");
        let changed = form::segments(ui, area, id, &mut self.tab, &tabs, true);
        form::end_group(ui);
        // How far down the tab reaches that has to be seen at once.
        let mut seen = row.rect.bottom();
        match self.tab {
            Tab::Tracking => self.mounting_check(ui, prefs, head),
            Tab::Device => self.device(ui, prefs, service, &view),
            Tab::Maintenance => self.maintenance(ui, prefs, &view),
            Tab::Magnetic => seen = self.calibration(ui, prefs, service, &view),
            Tab::Diagnostics => diagnostics(ui, &view, service),
        }
        form::end_group(ui);
        if changed {
            // Avoid scrolling to a partial row when the tab is only a few
            // points taller than the pane. Keep the listener fully in view,
            // unless that hides the magnetic grid: a session pauses tracking,
            // so the listener stands still and the grid has to be followed.
            let height = ui.clip_rect().height();
            let below = |rect: egui::Rect| ui.cursor().top() - rect.top() >= height;
            let target = if seen - preview.top() > height && below(row.rect) {
                row.rect
            } else if below(preview) {
                preview
            } else {
                ui.max_rect()
            };
            ui.scroll_to_rect(target, Some(egui::Align::Min));
        }
        self.confirm_operation(ui.ctx(), service, &view);
        if view.phase.busy() || view.magnetic.is_some() {
            ui.ctx().request_repaint_after(repaint_interval(view.phase));
        }
    }

    /// A different orientation source stops tracking, but never authorises
    /// losing access to an open magnetic session or an unverified stop.
    pub fn draw_remaining(&mut self, ui: &mut egui::Ui, service: &Service) {
        self.check = Check::default();
        self.confirmation = None;
        let view = service.view();
        if view.magnetic.is_some() || view.phase.busy() {
            self.session_controls(ui, service, &view);
            ui.ctx().request_repaint_after(repaint_interval(view.phase));
        }
    }

    /// What the sensor is doing once another source decides the orientation.
    fn session_controls(&mut self, ui: &mut egui::Ui, service: &Service, view: &View) {
        let cell = form::row(ui);
        let (status, tone) = if let Some(error) = self.error.as_ref().or(view.error.as_ref()) {
            (error.clone(), theme::WARNING)
        } else if view.magnetic.is_some() {
            (tr::pb_magnetic_active(), theme::WARNING)
        } else {
            (view.phase.label(), phase_tone(view.phase))
        };
        Setting::new("PoseBridge", &status)
            .ink(tone)
            .before(ui, cell, cell.slot(1).left());
        let id = ui.id().with("posebridge-session");
        if let Some(device) = &view.magnetic {
            self.end_calibration(ui, cell.slot(1), id, device, service, view);
        }
        if view.phase.busy() {
            self.stop_button(ui, cell.slot(0), id, service, view);
        }
        form::end_group(ui);
    }

    /// The state of the connection: what is wrong, what the sensor is doing,
    /// or what is still to be set.
    fn connection_note(&self, prefs: &Preferences, view: &View) -> (String, egui::Color32) {
        if let Some(error) = self.error.as_ref().or(view.error.as_ref()) {
            (error.clone(), theme::WARNING)
        } else if view.magnetic.is_some() {
            (tr::pb_magnetic_active(), theme::WARNING)
        } else if let Some(status) = summary_detail(view) {
            (status, phase_tone(view.phase))
        } else if prefs.device.id.is_empty() {
            (tr::pb_guide(), theme::LABEL)
        } else if let Err(error) = configuration(&prefs.device, true) {
            (
                error.trim_start_matches("invalid argument: ").to_owned(),
                theme::WARNING,
            )
        } else {
            (tr::pb_next_connection(), theme::LABEL)
        }
    }

    fn mounting_check(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences, head: &HeadSnapshot) {
        let mut cells = form::many(ui, 4);
        for motion in mounting::Motion::ALL {
            let instruction = motion.instruction();
            let prior = self.check.results[motion.axis()];
            let capture = self
                .check
                .capturing
                .filter(|(current, ..)| *current == motion);
            let ready = self.check.capturing.is_none() && self.check.source.is_some();
            let (note, ink, title, ready) = if let Some((_, _, until)) = capture {
                let left = until.saturating_duration_since(Instant::now());
                let seconds = format!("{:.1}", left.as_secs_f32());
                let text = match self.check.peak {
                    Some(peak) => tr::pb_capturing(
                        mounting::Motion::angle_of(peak.axis),
                        format!("{:.0}", peak.purity * 100.),
                        format!("{:.0}", peak.degrees),
                        seconds,
                    ),
                    None => tr::pb_seconds(seconds),
                };
                (text, theme::ACCENT_TEXT, tr::pb_stop(), true)
            } else if prior.is_some() {
                let (text, ink) = motion_result(motion, prior);
                (text, ink, tr::pb_retry(), ready)
            } else {
                (instruction.clone(), theme::LABEL, tr::pb_start(), ready)
            };
            let hint = format!("{instruction}\n{}", tr::pb_mounting_intro());
            let [button] = Setting::new(&motion.label(), &note)
                .ink(ink)
                .hint(&hint)
                .buttons(ui, cells.next(), [Button::new(&title).enabled(ready)]);
            if !button.clicked() {
                continue;
            }
            if capture.is_some() {
                self.check.capturing = None;
                self.check.peak = None;
            } else if let Some(pose) = head.measurement {
                self.check.start(motion, pose);
            }
        }
        self.check_result(ui, cells.next(), prefs);
    }

    fn check_result(&mut self, ui: &mut egui::Ui, cell: Cell, prefs: &mut Preferences) {
        let resolved = self.check.calibration.resolve();
        let name = tr::pb_check_result();
        let label = tr::pb_reset_check();
        let dirty = self.check.results.iter().any(Option::is_some)
            || self.check.capturing.is_some()
            || self.check.refused.is_some();
        let reset = Button::new(&label).enabled(dirty);
        let (message, tone) = if let Some(reason) = self.check.refused {
            (reason(), theme::WARNING)
        } else if self.check.source.is_none() {
            (tr::pb_mounting_connect(), theme::LABEL)
        } else {
            match resolved {
                Ok(found) if found == prefs.device.mounting => {
                    (tr::pb_mounting_agrees(), ui_kit::SUCCESS_TEXT)
                }
                Ok(found) => {
                    let words = tr::pb_mounting_describes(mounting_words(found).join(" · "));
                    let hint = tr::pb_use_mounting_note();
                    let take = tr::pb_use_mounting();
                    let [apply, reset] = Setting::new(&name, &words)
                        .ink(theme::WARNING)
                        .hint(&hint)
                        .buttons(ui, cell, [Button::primary(&take), reset]);
                    form::remark(ui, &hint, theme::LABEL);
                    if apply.on_hover_text(&hint).clicked() {
                        prefs.device.mounting = found;
                        self.check = Check::default();
                    } else if reset.clicked() {
                        self.check = Check::default();
                    }
                    return;
                }
                Err(reason) => (reason.text(), theme::LABEL),
            }
        };
        let [reset] = Setting::new(&name, &message)
            .ink(tone)
            .buttons(ui, cell, [reset]);
        if reset.clicked() {
            self.check = Check::default();
        }
    }

    /// Advance a capture, and close it when its window is up.
    ///
    /// Validate the source even when no capture is running: completed results
    /// must not survive a device change, reconnect or pending mounting edit.
    pub fn advance_check(
        &mut self,
        head: &HeadSnapshot,
        prefs: &Preferences,
        view: &View,
        enabled: bool,
    ) {
        let source = head
            .measurement
            .and_then(|_| CheckSource::current(head, prefs, view, enabled));
        if self.check.source != source {
            let interrupted = self.check.capturing.is_some();
            self.check = Check {
                source,
                refused: interrupted.then_some(tr::pb_refused_changed as fn() -> String),
                ..Check::default()
            };
        }
        let Some(source) = &self.check.source else {
            return;
        };
        let mounting = source.device.mounting;
        let Some((motion, start, until)) = self.check.capturing else {
            return;
        };
        let observation = mounting::observe(start, head.measurement.unwrap_or(start));
        if self
            .check
            .peak
            .is_none_or(|peak| observation.degrees > peak.degrees)
        {
            self.check.peak = Some(observation);
        }
        if Instant::now() < until {
            return;
        }
        self.check.capturing = None;
        let Some(peak) = self.check.peak.take() else {
            return;
        };
        self.check.results[motion.axis()] = Some(peak);
        self.check.refused = (!self.check.calibration.record(mounting, motion, peak)).then_some(
            if peak.degrees < mounting::MINIMUM_DEGREES {
                tr::pb_refused_small as fn() -> String
            } else {
                tr::pb_refused_mixed
            },
        );
    }

    /// Keep the four-second capture tied to live measurements if the
    /// listener switches pages or hides the window mid-motion.
    pub const fn capturing(&self) -> bool {
        self.check.capturing.is_some()
    }

    /// Runs from [`eframe::App::logic`], including when eframe skips the entire UI pass.
    pub fn guard_close(&mut self, context: &egui::Context, view: &View) {
        let guarded = view.guards_quit();
        if context.input(|i| i.viewport().close_requested()) && guarded && !self.allow_close {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.closing {
                context.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                context.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            self.closing = true;
        }
        if !self.closing {
            return;
        }
        if !guarded {
            self.allow_close = true;
            self.closing = false;
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        context.request_repaint_after(Duration::from_millis(100));
    }
    pub fn draw_close_prompt(
        &mut self,
        context: &egui::Context,
        service: &Service,
        over: dialog::Over,
    ) {
        if !self.closing {
            return;
        }
        let view = service.view();
        let (text, quit, ready, command) = if let Some(device) = &view.magnetic {
            let end = Command::Write(device.clone(), pb::DeviceCommand::MagStop);
            let ready = view.admits(&end);
            (tr::pb_close_magnetic(), tr::pb_end_and_quit(), ready, end)
        } else {
            let ready = view.phase != Phase::Stopping;
            (
                tr::pb_close_waiting(),
                tr::pb_cancel_and_quit(),
                ready,
                Command::Stop,
            )
        };
        let error = self.error.as_ref().or(view.error.as_ref()).cloned();
        let cells = 2
            + dialog::text_cells(context, over, &text)
            + error
                .as_deref()
                .map_or(0, |error| dialog::text_cells(context, over, error));
        let shown = dialog::show(context, over, "posebridge-close-prompt", cells, |sheet| {
            sheet.title(&tr::pb_close_title(), None);
            sheet.paragraph(&text, theme::TEXT);
            if let Some(error) = &error {
                sheet.paragraph(error, theme::WARNING);
            }
            sheet.actions(
                None,
                Some((&quit, dialog::Tone::Primary, ready)),
                &tr::pb_return(),
            )
        });
        if shown.inner == Some(dialog::Answer::Confirm) {
            self.send(service, command);
        } else if shown.inner.is_some() || shown.should_close() {
            self.closing = false;
        }
    }
}
fn motion_result(
    motion: mounting::Motion,
    result: Option<mounting::Observation>,
) -> (String, egui::Color32) {
    let Some(result) = result else {
        return (tr::pb_pending_test(), theme::LABEL);
    };
    let angle = mounting::Motion::angle_of(result.axis);
    if !result.usable() {
        (tr::pb_not_counted(), theme::WARNING)
    } else if result.axis != motion.axis() {
        (
            tr::pb_turned_wrong(angle, motion.reads_as()),
            theme::WARNING,
        )
    } else if !result.positive {
        (tr::pb_turned_reversed(angle), theme::WARNING)
    } else {
        (tr::pb_turned_correct(angle), ui_kit::SUCCESS_TEXT)
    }
}

/// How the sensor's pose is refined, smoothed and given up.
fn tracking(ui: &mut egui::Ui, cells: &mut Cells, prefs: &mut Preferences, service: &Service) {
    let state = service
        .enhancement
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .state
        .label();
    Setting::new(&tr::pb_enhance_short(), &state)
        .hint(&tr::pb_enhance_short_hint())
        .switch(ui, cells.next(), &mut prefs.enhanced_tracking);
    Setting::new(&tr::pb_smoothing_short(), "").level(
        ui,
        cells.next(),
        &mut prefs.smoothing_ms,
        None,
        &milliseconds(0.0..=50., 1),
    );
    let age = if prefs.enhanced_tracking {
        tr::pb_age_enhanced()
    } else {
        tr::pb_age_ordinary()
    };
    Setting::new(&tr::pb_expiry_short(), "").hint(&age).level(
        ui,
        cells.next(),
        &mut prefs.max_age_ms,
        None,
        &milliseconds(50..=500, 0),
    );
}

fn milliseconds<T>(range: std::ops::RangeInclusive<T>, decimals: usize) -> Level<T> {
    Level {
        range,
        suffix: " ms",
        speed: if decimals == 0 { 1. } else { 0.1 },
        decimals,
        neutral: None,
        enabled: true,
    }
}

fn repaint_interval(phase: Phase) -> Duration {
    if phase == Phase::Tracking {
        Duration::from_millis(33)
    } else {
        Duration::from_millis(100)
    }
}

/// The head status already describes the pose. Only add the sample rate or
/// device activity that the status cannot show.
fn summary_detail(view: &View) -> Option<String> {
    match view.phase {
        Phase::Idle => None,
        Phase::Tracking => view
            .snapshot
            .as_ref()
            .map(|snapshot| format!("{:.0} Hz", snapshot.status.actual_rate_hz)),
        Phase::Scanning => Some(tr::head_bridge_scanning()),
        Phase::Inspecting => Some(tr::head_bridge_inspecting()),
        Phase::Operating => Some(tr::head_bridge_operating()),
        Phase::Magnetic => Some(tr::head_bridge_magnetic()),
        Phase::Stopping => Some(tr::head_bridge_stopping()),
        Phase::Failed => Some(tr::head_bridge_failed()),
    }
}

fn phase_tone(phase: Phase) -> egui::Color32 {
    match phase {
        Phase::Failed => crate::theme::WARNING,
        Phase::Tracking => crate::theme::SUCCESS,
        Phase::Idle => crate::theme::MUTED,
        _ => crate::theme::TEXT,
    }
}
/// A resolved mounting in the words its three combo boxes use.
fn mounting_words(mounting: [i8; 3]) -> [String; 3] {
    std::array::from_fn(|index| {
        format!(
            "{} {}",
            mounting::direction(index),
            axis_name(mounting[index])
        )
    })
}
fn axis_name(axis: i8) -> String {
    match axis {
        -3 => "−Z".into(),
        -2 => "−Y".into(),
        -1 => "−X".into(),
        1 => "+X".into(),
        2 => "+Y".into(),
        3 => "+Z".into(),
        _ => tr::pb_choose_axis(),
    }
}
fn enhanced_profile(rate_register: Option<u16>) -> pb::OutputProfile {
    if pb::FULL_INERTIAL_20HZ_VALIDATED && rate_register == Some(7) {
        pb::OutputProfile::ExperimentalFullInertial20Hz
    } else {
        pb::OutputProfile::TimestampGyroQuaternion
    }
}
fn format_label(format: u16) -> String {
    match format {
        0x61 => tr::pb_format_euler(),
        0x81 => tr::pb_format_timestamp_euler(),
        0x84 => tr::pb_format_timestamp_quaternion(),
        0xa4 => tr::pb_format_gyro_quaternion(),
        0xe4 => tr::pb_format_full_inertial(),
        _ => tr::pb_format_unknown(),
    }
}
fn command_label(command: &pb::DeviceCommand) -> String {
    match command {
        pb::DeviceCommand::Algorithm { .. } => tr::pb_command_algorithm(),
        pb::DeviceCommand::ZeroYaw => tr::pb_command_zero_yaw(),
        pb::DeviceCommand::AngleReference => tr::pb_command_angle_reference(),
        pb::DeviceCommand::AccelCalibrate => tr::pb_command_accel(),
        pb::DeviceCommand::MagStart => tr::pb_command_mag_start(),
        pb::DeviceCommand::MagStop => tr::pb_command_mag_stop(),
        pb::DeviceCommand::Save => tr::pb_command_save(),
        pb::DeviceCommand::ResetDefaults => tr::pb_command_reset(),
        _ => tr::pb_command_other(),
    }
}
/// The same on a button, whose row already says what it acts on.
fn command_short(command: &pb::DeviceCommand) -> String {
    match command {
        pb::DeviceCommand::ZeroYaw => tr::pb_command_zero_yaw_short(),
        pb::DeviceCommand::AngleReference => tr::pb_command_angle_reference_short(),
        pb::DeviceCommand::AccelCalibrate => tr::pb_command_accel_short(),
        pb::DeviceCommand::Save => tr::pb_command_save_short(),
        pb::DeviceCommand::ResetDefaults => tr::pb_command_reset_short(),
        _ => command_label(command),
    }
}
fn command_effect(command: &pb::DeviceCommand) -> String {
    match command {
        pb::DeviceCommand::AngleReference => tr::pb_command_angle_reference_effect(),
        pb::DeviceCommand::ResetDefaults => tr::pb_command_reset_effect(),
        pb::DeviceCommand::Save => tr::pb_command_save_effect(),
        pb::DeviceCommand::ZeroYaw => tr::pb_command_zero_yaw_effect(),
        pb::DeviceCommand::AccelCalibrate => tr::pb_command_accel_effect(),
        pb::DeviceCommand::MagStart => tr::pb_command_mag_start_effect(),
        pb::DeviceCommand::Algorithm { .. } => tr::pb_command_algorithm_effect(),
        _ => tr::pb_command_other_effect(),
    }
}
fn operation_result(ui: &mut egui::Ui, view: &View) {
    if let Some(s) = &view.snapshot
        && let Some(op) = &s.operation
    {
        operation_lines(ui, op);
    }
}
/// One operation in the words every device operation is reported in: sent,
/// readback, completion and persistence, none of which is accuracy.
fn operation_lines(ui: &mut egui::Ui, op: &pb::OperationStatus) {
    let [outcome, record] = form::cells(ui);
    let result = format!(
        "{} · {:?} · {}",
        op.action,
        op.outcome,
        tr::pb_operation_persistence(op.persistence.as_str())
    );
    Setting::reading(&tr::pb_reports(), &result).plain(ui, outcome);
    // A Fluent number would round some 64-bit IDs.
    let source = tr::pb_operation_source(
        op.id.to_string(),
        op.source_id.clone().unwrap_or_else(tr::pb_unknown),
    );
    let flags = tr::pb_operation_flags(
        op.completion_observed.to_string(),
        op.register_verified.to_string(),
        op.command_sent.to_string(),
    );
    Setting::reading(&source, &flags).plain(ui, record);
    if let Some(message) = &op.message {
        form::remark(ui, message, theme::LABEL);
    }
}

/// One line of the diagnostics: its name, its value and what neither says.
struct Reading {
    name: String,
    value: String,
    hint: String,
}

impl Reading {
    fn new(name: String, value: String) -> Self {
        Self {
            name,
            value,
            hint: String::new(),
        }
    }

    fn hint(self, hint: String) -> Self {
        Self { hint, ..self }
    }
}

fn diagnostics(ui: &mut egui::Ui, view: &View, service: &Service) {
    let d = *service
        .enhancement
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    diagnostics_strip(ui, view, service, &d);
    form::end_group(ui);
    if let Some(warning) = &view.timing_warning {
        form::remark(ui, warning, theme::WARNING);
    }
    let mut lines = motion_readings(&d);
    lines.extend(link_readings(view));
    let mut cells = form::many(ui, lines.len());
    for line in &lines {
        Setting::reading(&line.name, &line.value)
            .hint(&line.hint)
            .plain(ui, cells.next());
    }
    if view.snapshot.is_some() {
        operation_result(ui, view);
    }
}

/// What tracking makes of the sensor's motion.
fn motion_readings(d: &super::enhancement::Diagnostics) -> Vec<Reading> {
    let dash = || "—".to_owned();
    let source = if d.orientation_source.is_empty() {
        tr::pb_unavailable()
    } else {
        d.orientation_source.to_owned()
    };
    let mut lines = vec![
        Reading::new(tr::pb_sensor_processing(), d.state.label()),
        Reading::new(tr::pb_acquisition_section(), tr::pb_attitude(source)),
    ];
    if let Some(w) = d.gyro {
        let [x, y, z] = w.map(|v| format!("{:.2}", v.to_degrees()));
        lines.push(Reading::new(
            tr::pb_angular_velocity(),
            tr::pb_gyro(x, y, z),
        ));
    }
    if let Some(a) = d.acceleration {
        let [x, y, z] = a.map(|v| format!("{v:.3}"));
        lines.push(Reading::new(
            tr::pb_accel_label(),
            tr::pb_acceleration(x, y, z),
        ));
    }
    let drift = d.drift_ppm.map_or_else(dash, |v| format!("{v:.0}"));
    let excess = d.excess_age_ms.map_or_else(dash, |v| format!("{v:.1}"));
    let residual = d.residual_degrees.map_or_else(dash, |v| format!("{v:.2}"));
    lines.extend([
        Reading::new(
            tr::pb_drift(),
            tr::pb_clock(drift, d.clock_ready.to_string()),
        )
        .hint(tr::pb_clock_note()),
        Reading::new(tr::pb_age(), tr::pb_excess(excess)).hint(tr::pb_device_time_note()),
        Reading::new(
            tr::pb_lead(),
            tr::pb_prediction(
                format!("{:.2}", d.prediction_degrees),
                format!("{:.1}", d.prediction_ms),
                residual,
            ),
        ),
        Reading::new(
            tr::pb_stream(),
            tr::pb_motion_samples(d.coalesced, d.overruns, d.samples),
        ),
    ]);
    lines
}

/// The link at a glance.
fn diagnostics_strip(
    ui: &mut egui::Ui,
    view: &View,
    service: &Service,
    d: &super::enhancement::Diagnostics,
) {
    let dash = || "—".to_owned();
    let age = service
        .sample
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|p| (p.age + p.queried_at.elapsed()).as_secs_f64() * 1000.);
    let rate = view.snapshot.as_ref().map(|s| s.status.actual_rate_hz);
    let row = form::row(ui);
    let left = form::readings(
        ui,
        row,
        [
            (
                &tr::pb_measured(),
                &rate.map_or_else(dash, |hz| format!("{hz:.1} Hz")),
                theme::TEXT,
            ),
            (
                &tr::pb_age(),
                &age.map_or_else(dash, |ms| format!("{ms:.1} ms")),
                theme::TEXT,
            ),
            (
                &tr::pb_lead(),
                &format!("{:.2}° / {:.1} ms", d.prediction_degrees, d.prediction_ms),
                theme::TEXT,
            ),
            (
                &tr::pb_drift(),
                &d.drift_ppm.map_or_else(dash, |n| format!("{n:+.0} ppm")),
                theme::TEXT,
            ),
        ],
    );
    Setting::new(&tr::pb_link_data(), &view.phase.label())
        .ink(phase_tone(view.phase))
        .before(ui, row, left);
}

/// What the connection itself reports.
fn link_readings(view: &View) -> Vec<Reading> {
    let Some(s) = &view.snapshot else {
        return vec![Reading::new(
            tr::pb_connection_details(),
            tr::pb_no_device_accessed(),
        )];
    };
    let time = s
        .pose
        .as_ref()
        .and_then(|p| p.sample_time)
        .map_or_else(tr::pb_sample_time_unavailable, |t| {
            tr::pb_sample_clock(t.clock_epoch, format!("{:?}", t.kind), t.time_ms)
        });
    vec![
        Reading::new(
            tr::pb_connection_details(),
            tr::pb_acquisition(format!("{:?}", s.status.state)),
        ),
        Reading::new(
            tr::pb_sample_rate(),
            tr::pb_samples(
                s.status.session_samples,
                format!("{:.1}", s.status.actual_rate_hz),
            ),
        ),
        Reading::new(
            tr::pb_delivery_label(),
            tr::pb_deliveries(
                s.status.delivery.max_frames_per_read,
                format!("{:.1}", view.delivery_hz),
                s.status.delivery.reads,
            ),
        ),
        Reading::new(
            tr::pb_link_data(),
            tr::pb_reconnects(s.status.invalid_poses, s.status.reconnect_count),
        ),
        Reading::new(tr::pb_time_label(), time).hint(tr::pb_device_time_note()),
        Reading::new(
            tr::pb_settings_action(),
            tr::pb_configuration_valid(
                s.descriptor
                    .device
                    .firmware_version
                    .clone()
                    .unwrap_or_else(tr::pb_unknown),
                s.descriptor.device.valid.to_string(),
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_translates_device_activity_without_a_new_sample() {
        let mut view = View::default();
        assert_eq!(summary_detail(&view), None);
        view.phase = Phase::Tracking;
        assert_eq!(summary_detail(&view), None);

        view.phase = Phase::Magnetic;
        assert_eq!(summary_detail(&view), Some(view.phase.label()));
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            assert_eq!(
                summary_detail(&view).as_deref(),
                Some("正在读取磁场 · 追踪已暂停")
            );
        });
    }

    #[test]
    fn preparation_keeps_unvalidated_full_frames_out_of_presets() {
        for rate in [None, Some(3), Some(7), Some(9), Some(11)] {
            let selected = enhanced_profile(rate);
            if !pb::FULL_INERTIAL_20HZ_VALIDATED || rate != Some(7) {
                assert!(matches!(
                    selected,
                    pb::OutputProfile::TimestampGyroQuaternion
                ));
            }
        }
    }
    #[test]
    fn hidden_close_is_guarded_until_device_work_and_magnetic_calibration_end() {
        for (minimized, occluded) in [(true, false), (false, true)] {
            let context = egui::Context::default();
            let mut panel = Panel::default();
            let mut input = egui::RawInput::default();
            let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            viewport.minimized = Some(minimized);
            viewport.occluded = Some(occluded);
            viewport.events.push(egui::ViewportEvent::Close);
            let mut view = View {
                phase: Phase::Operating,
                ..View::default()
            };
            // No UI pass runs: only viewport state is available to the close guard.
            let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
            let commands = &output.viewport_commands[&egui::ViewportId::ROOT];
            assert!(commands.contains(&egui::ViewportCommand::CancelClose));
            assert!(commands.contains(&egui::ViewportCommand::Minimized(false)));
            assert!(commands.contains(&egui::ViewportCommand::Visible(true)));
            assert!(commands.contains(&egui::ViewportCommand::Focus));
            assert!(panel.closing);

            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .events
                .clear();
            // Completing/cancelling a write is insufficient if magnetic calibration persists.
            view.phase = Phase::Idle;
            view.magnetic = Some(Device::default());
            let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
            assert!(output.viewport_commands.is_empty());
            assert!(panel.closing);

            view.phase = Phase::Stopping;
            view.magnetic = None;
            let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
            assert!(output.viewport_commands.is_empty());
            assert!(panel.closing);

            view.phase = Phase::Idle;
            let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
            assert!(
                output.viewport_commands[&egui::ViewportId::ROOT]
                    .contains(&egui::ViewportCommand::Close)
            );
            assert!(!panel.closing);
        }
    }
    #[test]
    fn session_writes_guard_a_hidden_quit_until_their_outcome_is_published() {
        let context = egui::Context::default();
        let mut panel = Panel::default();
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        viewport.minimized = Some(true);
        viewport.events.push(egui::ViewportEvent::Close);
        let mut view = View {
            phase: Phase::Magnetic,
            session_write_pending: true,
            ..View::default()
        };
        // The write is queued, before PoseBridge has an operation to publish.
        let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
        let commands = &output.viewport_commands[&egui::ViewportId::ROOT];
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(commands.contains(&egui::ViewportCommand::Minimized(false)));
        assert!(panel.closing);
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .clear();
        // A subsequent logic tick must not mistake the session for idle work.
        let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
        assert!(output.viewport_commands.is_empty());
        assert!(panel.closing);
        // SAVE finished. The session can remain open and read-only while quit
        // proceeds; it must not require a separate Close session click.
        view.session_write_pending = false;
        let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
        assert!(
            output.viewport_commands[&egui::ViewportId::ROOT]
                .contains(&egui::ViewportCommand::Close)
        );
        assert!(!panel.closing);
    }
    #[test]
    fn idle_or_read_only_session_close_does_not_restore_or_block_a_hidden_window() {
        for phase in [Phase::Idle, Phase::Magnetic] {
            let context = egui::Context::default();
            let mut panel = Panel::default();
            let mut input = egui::RawInput::default();
            let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            viewport.minimized = Some(true);
            viewport.events.push(egui::ViewportEvent::Close);
            let view = View {
                phase,
                ..View::default()
            };
            let output = context.run_logic(&input, |ctx| panel.guard_close(ctx, &view));
            assert!(output.viewport_commands.is_empty());
            assert!(!panel.closing);
        }
    }
    #[test]
    fn drawing_every_inline_tab_never_accesses_hardware() {
        let context = egui::Context::default();
        crate::theme::install(&context);
        let service = Service::new();
        let mut panel = Panel::default();
        let mut prefs = Preferences::default();
        for tab in [
            Tab::Tracking,
            Tab::Device,
            Tab::Maintenance,
            Tab::Magnetic,
            Tab::Diagnostics,
        ] {
            panel.tab = tab;
            let sizes = [egui::vec2(636., 1700.), egui::vec2(850., 1100.)];
            for (language, size) in crate::i18n::Language::ALL
                .into_iter()
                .flat_map(|language| sizes.map(|size| (language, size)))
            {
                let mut output = crate::i18n::with_language(language, || {
                    context.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ui| {
                            let console = layout_tests::console(ui);
                            panel.draw_inline(
                                ui,
                                &mut prefs,
                                &HeadSnapshot::default(),
                                &service,
                                Some(console),
                            );
                        },
                    )
                });
                output.textures_delta.clear();
                super::layout_tests::assert_text_fits(&output);
                assert_eq!(output.viewport_output.len(), 1);
                assert!(!output.shapes.is_empty());
            }
        }
        assert_eq!(service.view().request, 0);
        assert!(service.view().snapshot.is_none());
        assert_eq!(prefs.device.mounting, [0; 3]);
    }
}

#[cfg(test)]
#[path = "ui/mounting_tests.rs"]
mod mounting_tests;

mod calibration;
mod device;
#[cfg(test)]
mod layout_tests;
