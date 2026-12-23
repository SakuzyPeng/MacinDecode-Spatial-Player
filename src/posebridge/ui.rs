//! UI issues explicit commands; opening this panel never accesses hardware.
use super::configuration::Settings;
use super::service::{Command, Phase, Service, View, configuration};
use super::{Device, Preferences, Transport, mounting};
use crate::app::dialog;
use crate::app::settings_rows::{self as rows, Style};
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
    /// Reuse the player listener and its camera. The settings page owns scrolling.
    pub fn draw_inline(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        head: &HeadSnapshot,
        service: &Service,
        controls: Option<egui::Rect>,
    ) {
        let view = service.view();
        let enabled = controls.is_some();
        let cols = rows::Columns::new(ui.max_rect());
        let area = controls.unwrap_or_else(|| {
            let note = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
            rows::text(ui, note, &tr::head_bridge_output(), theme::LABEL);
            rows::band(ui, 4. * ui_kit::NAV_CELL_HEIGHT)
        });
        let label_end = if enabled {
            cols.control_mid
        } else {
            cols.name_end
        };
        let mut console = rows::child(ui, area);
        let mut grid = rows::Rows::default();
        let line = grid.full(&mut console);
        let [title, body] = rows::at(&console, line, label_end);
        rows::text(&mut console, title, &tr::pb_sensor(), theme::LABEL);
        let connection = cols.actions(&console, body);
        self.connection_bar(&mut console, connection, prefs, service, &view, enabled);
        self.sync_settings(prefs, &view);
        self.advance_check(head, prefs, &view, enabled);
        tracking(
            &mut console,
            head,
            prefs,
            service,
            cols,
            label_end,
            &mut grid,
        );
        let line = grid.full(&mut console);
        self.connection_note(&mut console, line, prefs, &view);
        let mut bar = rows::Rows::default();
        let choices = bar.row(ui, &tr::pb_tools());
        let tabs = [
            (Tab::Tracking, tr::pb_mounting_check()),
            (Tab::Device, tr::pb_tab_device()),
            (Tab::Maintenance, tr::pb_tab_maintenance()),
            (Tab::Magnetic, tr::pb_tab_magnetic()),
            (Tab::Diagnostics, tr::pb_tab_diagnostics()),
        ];
        let changed = rows::choices(ui, choices, "posebridge-tabs", &mut self.tab, &tabs, true);
        match self.tab {
            Tab::Tracking => self.mounting_check(ui, prefs, head),
            Tab::Device => self.device(ui, prefs, service, &view),
            Tab::Maintenance => self.maintenance(ui, prefs, &view),
            Tab::Magnetic => self.calibration(ui, prefs, service, &view, &mut bar),
            Tab::Diagnostics => diagnostics(ui, &view, service),
        }
        if changed {
            // Avoid scrolling to a partial row when the tab is only a few
            // points taller than the pane. Keep the listener fully in view.
            let target = if ui.cursor().top() - area.top() >= ui.clip_rect().height() {
                area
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

    fn session_controls(&mut self, ui: &mut egui::Ui, service: &Service, view: &View) {
        let mut grid = rows::Rows::default();
        let cell = grid.row(ui, "PoseBridge");
        let [status, end, close] = rows::Columns::new(ui.max_rect()).actions(ui, cell);
        if let Some(device) = &view.magnetic {
            let command = Command::Write(device.clone(), pb::DeviceCommand::MagStop);
            rows::text(ui, status, &tr::pb_magnetic_active(), theme::WARNING);
            if rows::action(
                ui,
                end,
                &tr::pb_end_calibration(),
                Style::Primary,
                view.admits(&command),
            )
            .clicked()
            {
                self.send(service, command);
            }
        } else {
            rows::text(ui, status, &view.phase.label(), phase_tone(view.phase));
        }
        if view.phase.busy() {
            self.stop_button(ui, close, service, view);
        }
        if let Some(error) = self.error.as_ref().or(view.error.as_ref()) {
            let line = grid.full(ui);
            rows::text(ui, line, error, theme::WARNING);
        }
    }

    fn connection_note(
        &self,
        ui: &mut egui::Ui,
        cell: egui::Rect,
        prefs: &Preferences,
        view: &View,
    ) {
        let (text, tone) = if let Some(error) = self.error.as_ref().or(view.error.as_ref()) {
            (error.clone(), theme::WARNING)
        } else if view.magnetic.is_some() {
            (tr::pb_magnetic_active(), theme::WARNING)
        } else if let Some(status) = summary_detail(view) {
            let transport = match prefs.device.transport {
                Transport::Ble => "BLE",
                Transport::Usb => "USB",
            };
            (format!("{transport} · {status}"), phase_tone(view.phase))
        } else if prefs.device.id.is_empty() {
            (tr::pb_guide(), theme::LABEL)
        } else if let Err(error) = configuration(&prefs.device, true) {
            (
                error.trim_start_matches("invalid argument: ").to_owned(),
                theme::WARNING,
            )
        } else {
            (tr::pb_next_connection(), theme::LABEL)
        };
        rows::text(ui, cell, &text, tone);
    }

    fn mounting_check(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences, head: &HeadSnapshot) {
        let mut grid = rows::Rows::default();
        let cols = rows::Columns::new(ui.max_rect());
        for motion in mounting::Motion::ALL {
            let body = grid.row(ui, &motion.label());
            let [status, rest] = rows::at(ui, body, cols.control_mid);
            let [guide, action] = rows::at(ui, rest, cols.actions_mid);
            rows::text(ui, guide, &motion.instruction(), theme::TEXT_SECONDARY)
                .on_hover_text(tr::pb_mounting_intro());
            let prior = self.check.results[motion.axis()];
            if let Some((_, _, until)) = self
                .check
                .capturing
                .filter(|(current, ..)| *current == motion)
            {
                let seconds = format!(
                    "{:.1}",
                    until
                        .saturating_duration_since(Instant::now())
                        .as_secs_f32()
                );
                let text = match self.check.peak {
                    Some(peak) => tr::pb_capturing(
                        mounting::Motion::angle_of(peak.axis),
                        format!("{:.0}", peak.purity * 100.),
                        format!("{:.0}", peak.degrees),
                        seconds,
                    ),
                    None => tr::pb_seconds(seconds),
                };
                rows::text(ui, status, &text, theme::ACCENT_TEXT);
                if rows::action(ui, action, &tr::pb_stop(), Style::Plain, true).clicked() {
                    self.check.capturing = None;
                    self.check.peak = None;
                }
            } else {
                let (text, colour) = motion_result(motion, prior);
                rows::text(ui, status, &text, colour);
                let title = if prior.is_some() {
                    tr::pb_retry()
                } else {
                    tr::pb_start()
                };
                if rows::action(
                    ui,
                    action,
                    &title,
                    Style::Plain,
                    self.check.capturing.is_none() && self.check.source.is_some(),
                )
                .clicked()
                    && let Some(pose) = head.measurement
                {
                    self.check.start(motion, pose);
                }
            }
        }
        self.check_result(ui, prefs);
    }

    fn check_result(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences) {
        let mut grid = rows::Rows::default();
        let cell = grid.row(ui, &tr::pb_check_result());
        let [body, reset] = rows::at(ui, cell, rows::Columns::new(ui.max_rect()).actions_mid);
        let (message, tone) = if let Some(reason) = self.check.refused {
            (reason(), theme::WARNING)
        } else if self.check.source.is_none() {
            (tr::pb_mounting_connect(), theme::LABEL)
        } else {
            match self.check.calibration.resolve() {
                Ok(resolved) if resolved == prefs.device.mounting => {
                    (tr::pb_mounting_agrees(), ui_kit::SUCCESS_TEXT)
                }
                Ok(resolved) => {
                    let [text, apply] = rows::tail(ui, body, reset.width());
                    rows::text(
                        ui,
                        text,
                        &tr::pb_mounting_describes(mounting_words(resolved).join(" · ")),
                        theme::WARNING,
                    );
                    if rows::action(ui, apply, &tr::pb_use_mounting(), Style::Primary, true)
                        .on_hover_text(tr::pb_use_mounting_note())
                        .clicked()
                    {
                        prefs.device.mounting = resolved;
                        self.check = Check::default();
                    }
                    let note = grid.full(ui);
                    rows::text(ui, note, &tr::pb_use_mounting_note(), theme::LABEL);
                    (String::new(), theme::LABEL)
                }
                Err(reason) => (reason.text(), theme::LABEL),
            }
        };
        if !message.is_empty() {
            rows::text(ui, body, &message, tone);
        }
        let dirty = self.check.results.iter().any(Option::is_some)
            || self.check.capturing.is_some()
            || self.check.refused.is_some();
        if rows::action(ui, reset, &tr::pb_reset_check(), Style::Plain, dirty).clicked() {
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

fn tracking(
    ui: &mut egui::Ui,
    head: &HeadSnapshot,
    prefs: &mut Preferences,
    service: &Service,
    cols: rows::Columns,
    label_end: f32,
    grid: &mut rows::Rows,
) {
    let mut line = |ui: &mut egui::Ui, name: String| {
        let row = grid.full(ui);
        let [title, body] = rows::at(ui, row, label_end);
        rows::text(ui, title, &name, theme::LABEL);
        body
    };
    let pose = line(ui, tr::head_pose());
    let angles = head.pose.euler();
    for ((label, value), cell) in [
        tr::pb_angle_yaw(),
        tr::pb_angle_pitch(),
        tr::pb_angle_roll(),
    ]
    .into_iter()
    .zip(angles)
    .zip(rows::thirds(ui, pose))
    {
        rows::text(ui, cell, &format!("{label} {value:+.1}°"), theme::TEXT);
    }
    let body = line(ui, tr::pb_enhance_short());
    let [toggle, status] = rows::at(ui, body, cols.control_end);
    rows::boolean(ui, toggle, &mut prefs.enhanced_tracking);
    let state = service
        .enhancement
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .state
        .label();
    rows::text(ui, status, &state, theme::TEXT_SECONDARY).on_hover_text(tr::pb_enhancement_hint());
    let smoothing = line(ui, tr::pb_smoothing_short());
    timer(
        ui,
        smoothing,
        cols.actions_mid,
        &mut prefs.smoothing_ms,
        0.0..=50.,
        &tr::pb_smoothing(),
    );
    let age = line(ui, tr::pb_expiry_short());
    timer(
        ui,
        age,
        cols.actions_mid,
        &mut prefs.max_age_ms,
        50..=500,
        &if prefs.enhanced_tracking {
            tr::pb_age_enhanced()
        } else {
            tr::pb_age_ordinary()
        },
    );
}

fn timer<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    cell: egui::Rect,
    readout: f32,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    note: &str,
) {
    let [rail, number] = rows::at(ui, cell, readout);
    let mut inner = rows::child(ui, rail.shrink2(egui::vec2(10., 0.)));
    inner.spacing_mut().slider_width = inner.available_width();
    inner.horizontal_centered(|ui| {
        ui.add(ui_kit::slider(
            egui::Slider::new(value, range.clone()).show_value(false),
        ))
        .on_hover_text(note);
    });
    let mut editor = rows::child(ui, number);
    editor.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
    editor.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    editor
        .put(
            number.shrink2(egui::vec2(2., 3.)),
            egui::DragValue::new(value).range(range).suffix(" ms"),
        )
        .on_hover_text(note);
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
    let mut grid = rows::Rows::default();
    let cell = grid.row(ui, &tr::pb_reports());
    let [outcome, source] = rows::split(ui, cell);
    rows::text(
        ui,
        outcome,
        &format!("{} · {:?}", op.action, op.outcome),
        theme::TEXT,
    );
    // A Fluent number would round some 64-bit IDs.
    rows::text(
        ui,
        source,
        &tr::pb_operation_source(
            op.id.to_string(),
            op.source_id.clone().unwrap_or_else(tr::pb_unknown),
        ),
        theme::LABEL,
    );
    for line in [
        tr::pb_operation_flags(
            op.completion_observed.to_string(),
            op.register_verified.to_string(),
            op.command_sent.to_string(),
        ),
        tr::pb_operation_persistence(op.persistence.as_str()),
    ]
    .into_iter()
    .chain(op.message.clone())
    {
        let cell = grid.full(ui);
        rows::text(ui, cell, &line, theme::TEXT_SECONDARY);
    }
}
fn diagnostics(ui: &mut egui::Ui, view: &View, service: &Service) {
    let d = *service
        .enhancement
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dash = || "—".to_owned();
    diagnostics_strip(ui, view, service, &d);
    let mut grid = rows::Rows::default();
    if let Some(warning) = &view.timing_warning {
        let row = grid.full(ui);
        rows::text(ui, row, warning, theme::WARNING);
    }
    let mut report = |label: String, value: String| {
        let body = grid.row(ui, &label);
        rows::text(ui, body, &value, theme::TEXT_SECONDARY)
    };
    report(tr::pb_sensor_processing(), d.state.label());
    report(
        tr::pb_acquisition_section(),
        tr::pb_attitude(if d.orientation_source.is_empty() {
            tr::pb_unavailable()
        } else {
            d.orientation_source.to_owned()
        }),
    );
    if let Some(w) = d.gyro {
        report(
            tr::pb_angular_velocity(),
            tr::pb_gyro(
                format!("{:.2}", w[0].to_degrees()),
                format!("{:.2}", w[1].to_degrees()),
                format!("{:.2}", w[2].to_degrees()),
            ),
        );
    }
    if let Some([ax, ay, az]) = d.acceleration {
        report(
            tr::pb_accel_label(),
            tr::pb_acceleration(format!("{ax:.3}"), format!("{ay:.3}"), format!("{az:.3}")),
        );
    }
    report(
        tr::pb_drift(),
        tr::pb_clock(
            d.drift_ppm.map_or_else(dash, |v| format!("{v:.0}")),
            d.clock_ready.to_string(),
        ),
    )
    .on_hover_text(tr::pb_clock_note());
    report(
        tr::pb_age(),
        tr::pb_excess(d.excess_age_ms.map_or_else(dash, |v| format!("{v:.1}"))),
    )
    .on_hover_text(tr::pb_device_time_note());
    report(
        tr::pb_lead(),
        tr::pb_prediction(
            format!("{:.2}", d.prediction_degrees),
            format!("{:.1}", d.prediction_ms),
            d.residual_degrees.map_or_else(dash, |v| format!("{v:.2}")),
        ),
    );
    report(
        tr::pb_stream(),
        tr::pb_motion_samples(d.coalesced, d.overruns, d.samples),
    );
    link_details(ui, view, &mut grid);
}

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
    let strip = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    ui.painter()
        .rect_filled(strip.with_max_y(strip.bottom() - 1.), 0., theme::STAGE);
    let [title, body] = rows::at(ui, strip, rows::name_divider(strip));
    let [label, status] = stack(title);
    rows::text(ui, label, &tr::pb_link_data(), theme::LABEL);
    rows::text(ui, status, &view.phase.label(), phase_tone(view.phase));
    let readings = [
        (
            tr::pb_measured(),
            rate.map_or_else(dash, |hz| format!("{hz:.1} Hz")),
        ),
        (
            tr::pb_age(),
            age.map_or_else(dash, |ms| format!("{ms:.1} ms")),
        ),
        (
            tr::pb_lead(),
            format!("{:.2}° / {:.1} ms", d.prediction_degrees, d.prediction_ms),
        ),
        (
            tr::pb_drift(),
            d.drift_ppm.map_or_else(dash, |n| format!("{n:+.0} ppm")),
        ),
    ];
    for (i, (name, value)) in readings.into_iter().enumerate() {
        let cell = rows::part(body, i, 4);
        if i > 0 {
            rows::at(ui, cell, cell.left());
        }
        let [label, stat] = stack(cell);
        rows::text(ui, label, &name, theme::LABEL);
        rows::text(ui, stat, &value, theme::TEXT);
    }
}

fn link_details(ui: &mut egui::Ui, view: &View, grid: &mut rows::Rows) {
    let mut report = |label: String, value: String| {
        let body = grid.row(ui, &label);
        rows::text(ui, body, &value, theme::TEXT_SECONDARY)
    };
    if let Some(s) = &view.snapshot {
        report(
            tr::pb_connection_details(),
            tr::pb_acquisition(format!("{:?}", s.status.state)),
        );
        report(
            tr::pb_sample_rate(),
            tr::pb_samples(
                s.status.session_samples,
                format!("{:.1}", s.status.actual_rate_hz),
            ),
        );
        report(
            tr::pb_delivery_label(),
            tr::pb_deliveries(
                s.status.delivery.max_frames_per_read,
                format!("{:.1}", view.delivery_hz),
                s.status.delivery.reads,
            ),
        );
        report(
            tr::pb_link_data(),
            tr::pb_reconnects(s.status.invalid_poses, s.status.reconnect_count),
        );
        let time = s
            .pose
            .as_ref()
            .and_then(|p| p.sample_time)
            .map_or_else(tr::pb_sample_time_unavailable, |t| {
                tr::pb_sample_clock(t.clock_epoch, format!("{:?}", t.kind), t.time_ms)
            });
        report(tr::pb_time_label(), time).on_hover_text(tr::pb_device_time_note());
        report(
            tr::pb_settings_action(),
            tr::pb_configuration_valid(
                s.descriptor
                    .device
                    .firmware_version
                    .clone()
                    .unwrap_or_else(tr::pb_unknown),
                s.descriptor.device.valid.to_string(),
            ),
        );
        operation_result(ui, view);
    } else {
        report(tr::pb_connection_details(), tr::pb_no_device_accessed());
    }
}

fn stack(cell: egui::Rect) -> [egui::Rect; 2] {
    [
        cell.with_max_y(cell.center().y),
        cell.with_min_y(cell.center().y),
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
            for language in crate::i18n::Language::ALL {
                let mut output = crate::i18n::with_language(language, || {
                    context.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(636., 1200.),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            let area = rows::band(ui, 232.).with_min_x(232.);
                            panel.draw_inline(
                                ui,
                                &mut prefs,
                                &HeadSnapshot::default(),
                                &service,
                                Some(area),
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
