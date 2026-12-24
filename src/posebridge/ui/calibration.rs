//! The magnetic calibration page: one `PoseBridge` magnetic session in the
//! stages `docs/POSEBRIDGE-MAGNETIC.md` walks through, the coverage grid each
//! sweep is steered by, and the three commands a session takes.
//!
//! Every number drawn here is the player's own reading of the field the sensor
//! reports, never a verdict on the sensor's calibration. Nothing here reaches
//! the listener or a renderer, and drawing the page opens nothing: a session
//! starts from its own button.
use super::{
    Button, Cell, Command, Panel, Phase, Preferences, Service, Setting, Tab, View, configuration,
    egui, form, mounting_words, operation_lines, pb,
};
use crate::app::settings_form::Beside;
use crate::i18n::tr;
use crate::posebridge::coverage::{self, CELLS, COLUMNS, ROWS};
use crate::posebridge::magnetic::{self, Sweep, Units};
use crate::theme;
use std::time::{Duration, Instant};

/// Readings at which a cell's fill stops deepening. Past it a cell looks no
/// further along, so the grid cannot be read as a progress bar.
const FULL_AT: u16 = 6;
/// Where the spread readout changes tone. Provisional, like the fit's own
/// thresholds, until a real headset has been measured.
const LOW_SPREAD: f64 = 0.03;
const HIGH_SPREAD: f64 = 0.08;
/// The spread the scale beside the readout reaches across.
const SPREAD_SCALE: f64 = 0.12;
/// How long an instruction stays before a different one replaces it, unless
/// its target is read first. Two nearly equal components of the turn would
/// otherwise swap the words at the rate readings arrive.
const HOLD: Duration = Duration::from_millis(1200);
/// Room left of the grid for the row labels, below it for the columns', and
/// above it for the half of the top label that stands over its edge.
const ROW_LABELS: f32 = 44.;
const COLUMN_LABELS: f32 = 20.;
const EDGE: f32 = 8.;
/// The labels' size, the latest reading's marker, and the instruction's size:
/// the one line on the page meant to be read at arm's length.
const LABEL_SIZE: f32 = 11.;
const MARKER: f32 = 7.;
const INSTRUCTION_SIZE: f32 = 17.;

/// `MUTED`, `ACCENT` and `SUCCESS` deepened in the same hue to 4.8, 4.7 and
/// 5.5 : 1 on `BACKGROUND`, for small text and the grid's centre axes; the
/// originals reach only 3.0 to 3.7 : 1.
const MUTED_DEEP: egui::Color32 = egui::Color32::from_rgb(0x7a, 0x6b, 0x57);
const ACCENT_DEEP: egui::Color32 = egui::Color32::from_rgb(0xa8, 0x5a, 0x22);
const SUCCESS_DEEP: egui::Color32 = egui::Color32::from_rgb(0x4e, 0x6b, 0x51);

/// Where a session stands, as the page draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// No session: what one does, how to prepare, and the button that opens it.
    Intro,
    /// Asked for, and not reading yet.
    Opening,
    /// Reading, with no calibration running: the sweep before.
    Before,
    /// The sensor is calibrating, and not because this session asked it to.
    External,
    /// A calibration this session started, from its start to its verified end.
    During,
    /// After the end: the sweep after, and saving.
    After,
    /// Closing, closed or failed, and what that left behind.
    Ended,
}

impl Stage {
    fn of(view: &View) -> Self {
        let Some(session) = &view.magnetic_session else {
            return if view.phase == Phase::Magnetic {
                Self::Opening
            } else {
                Self::Intro
            };
        };
        if view.phase != Phase::Magnetic {
            return Self::Ended;
        }
        match session.phase {
            pb::MagneticPhase::Idle | pb::MagneticPhase::Opening => Self::Opening,
            pb::MagneticPhase::Monitoring => Self::Before,
            pb::MagneticPhase::ExternalCalibration => Self::External,
            pb::MagneticPhase::Starting
            | pb::MagneticPhase::Calibrating
            | pb::MagneticPhase::Stopping => Self::During,
            // The page offers a save only after an end.
            pb::MagneticPhase::Calibrated | pb::MagneticPhase::Saving => Self::After,
            pb::MagneticPhase::Closed | pb::MagneticPhase::Failed => Self::Ended,
        }
    }

    /// The sweep a stage steers, if it steers one.
    const fn sweep(self) -> Option<Sweep> {
        match self {
            Self::Before => Some(Sweep::Before),
            Self::During => Some(Sweep::During),
            Self::After => Some(Sweep::After),
            Self::Intro | Self::Opening | Self::External | Self::Ended => None,
        }
    }
}

/// The instruction on screen, the sweep it steers, and since when.
#[derive(Default)]
pub(super) struct Instruction {
    shown: Option<(Sweep, coverage::Next, Instant)>,
}

impl Instruction {
    /// What to show for `sweep` at `now`. A different instruction replaces the
    /// one on screen once that has been up for [`HOLD`], or at once when its
    /// target has been read or the sweep is another one.
    fn hold(
        &mut self,
        sweep: Sweep,
        snapshot: &coverage::Snapshot,
        now: Instant,
    ) -> Option<coverage::Next> {
        let latest = snapshot.next;
        if let Some((held, shown, since)) = self.shown
            && held == sweep
            && latest.is_some()
        {
            if latest == Some(shown) {
                return latest;
            }
            if snapshot.counts[shown.cell] == 0 && now.saturating_duration_since(since) < HOLD {
                return Some(shown);
            }
        }
        self.shown = latest.map(|next| (sweep, next, now));
        latest
    }
}

/// What a button in a session's row does.
enum Action {
    /// Send a command into the session at once.
    Send(pb::DeviceCommand),
    /// Send one through the confirmation dialog, which says what it does.
    Confirm(pb::DeviceCommand),
    /// Close the session.
    Close,
}

/// Remarks under the plot, two to a row like the settings.
#[derive(Default)]
struct Notes(Vec<(String, egui::Color32)>);

impl Notes {
    fn add(&mut self, text: String, tone: egui::Color32) {
        self.0.push((text, tone));
    }

    fn draw(self, ui: &mut egui::Ui) {
        let mut cells = form::many(ui, self.0.len());
        for (text, tone) in self.0 {
            form::sentence(ui, cells.next().rect, &text, tone);
        }
    }
}

impl Panel {
    /// Returns where the grid ends, or the last row that matters without one.
    pub(super) fn calibration(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
    ) -> f32 {
        let stage = Stage::of(view);
        let session = view.magnetic_session.as_ref();
        if let (Some(sweep), Some(session)) = (stage.sweep(), session) {
            return self.sweep(ui, service, view, session, sweep);
        }
        let top = ui.cursor().top();
        self.instruction = Instruction::default();
        match (stage, session) {
            (Stage::External, Some(session)) => {
                self.session_row(
                    ui,
                    service,
                    view,
                    Some(session),
                    (tr::pb_mag_external(), theme::WARNING),
                    &[
                        (tr::pb_close_session(), Action::Close),
                        (
                            tr::pb_end_calibration(),
                            Action::Send(pb::DeviceCommand::MagStop),
                        ),
                    ],
                );
                let mut notes = Notes::default();
                notes.add(tr::pb_mag_external_note(), theme::WARNING);
                notes.add(tr::pb_mag_external_end(), theme::WARNING);
                details(&mut notes, session, true);
                notes.draw(ui);
            }
            (Stage::Ended, Some(session)) => self.ended(ui, prefs, service, view, session),
            (Stage::Opening, _) => {
                let status = format!("{} · {}", device_name(view), tr::pb_mag_opening());
                self.session_row(
                    ui,
                    service,
                    view,
                    None,
                    (status, MUTED_DEEP),
                    &[(tr::pb_close_session(), Action::Close)],
                );
            }
            _ => return self.intro(ui, prefs, service, view),
        }
        top
    }

    /// One sweep of a session: what to do, the grid it fills and what the
    /// readings come to.
    fn sweep(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        sweep: Sweep,
    ) -> f32 {
        let disabled = self.sweep_header(ui, service, view, session, sweep);
        let (text, tone) = match sweep {
            Sweep::Before => (tr::pb_mag_fill_grid(), theme::TEXT),
            Sweep::During => {
                let status = match session.phase {
                    pb::MagneticPhase::Starting => tr::pb_mag_starting(),
                    pb::MagneticPhase::Stopping => tr::pb_mag_ending(),
                    _ => tr::pb_mag_end_only(),
                };
                (status, theme::WARNING)
            }
            Sweep::After => (tr::pb_mag_sweep_again(), theme::TEXT),
        };
        form::remark(ui, &text, tone);
        form::end_group(ui);
        let snapshot = session.sweep(sweep);
        let next = self.instruction.hold(sweep, snapshot, Instant::now());
        sweep_view(ui, snapshot, next, Some(session));
        let bottom = ui.cursor().top();
        let mut notes = Notes::default();
        if sweep == Sweep::After {
            let before = session.sweep(Sweep::Before);
            comparison(ui, before, snapshot, session.units, &mut notes);
        } else {
            readings(ui, snapshot, session.units, &mut notes);
        }
        // They stand below the plot, so that none moves it mid-sweep.
        for message in disabled {
            notes.add(message, MUTED_DEEP);
        }
        self.sweep_notes(ui, service, view, session, sweep, notes);
        if let Some(operation) = &session.operation {
            operation_lines(ui, operation);
        }
        bottom
    }

    /// The highlighted stage follows sensor readback. Only the buttons beside
    /// it can start a transition.
    fn sweep_header(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        sweep: Sweep,
    ) -> Vec<String> {
        let name = device_name(view);
        let time = clock(session.statistics.elapsed_ns);
        let caption = if sweep == Sweep::During && session.phase != pb::MagneticPhase::Starting {
            format!("{time} · {name}")
        } else {
            name
        };
        let tone = if sweep == Sweep::During {
            theme::WARNING
        } else {
            theme::LABEL
        };
        let close = (tr::pb_close_session(), Action::Close);
        let actions = match sweep {
            Sweep::Before => vec![
                close,
                (
                    tr::pb_mag_start(),
                    Action::Confirm(pb::DeviceCommand::MagStart),
                ),
            ],
            Sweep::During => vec![(
                tr::pb_end_calibration(),
                Action::Send(pb::DeviceCommand::MagStop),
            )],
            Sweep::After => vec![
                close,
                (
                    tr::pb_mag_save_short(),
                    Action::Confirm(pb::DeviceCommand::Save),
                ),
            ],
        };
        let row = form::row(ui);
        let wide = row.wide();
        let control = row.control();
        // Under the left half's controls or, in a narrow pane, before the
        // buttons. It keeps its place whichever stage has one of them.
        let stages = if form::paired(row.rect) {
            row.boxed(wide.left(), wide.left() + control.width())
        } else {
            row.boxed(
                control.left() - form::GAP - 160.,
                control.left() - form::GAP,
            )
        };
        Setting::new(&tr::pb_mag_session(), &caption)
            .ink(tone)
            .before(ui, row, stages.left());
        stage_indicator(ui, stages, sweep);
        self.session_buttons(ui, service, view, session, row, &actions)
    }

    fn sweep_notes(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        sweep: Sweep,
        mut notes: Notes,
    ) {
        if !session.active
            && !matches!(
                session.phase,
                pb::MagneticPhase::Starting
                    | pb::MagneticPhase::Stopping
                    | pb::MagneticPhase::Saving
            )
        {
            notes.add(tr::pb_mag_no_fresh(), theme::WARNING);
        }
        match sweep {
            Sweep::Before => notes.add(tr::pb_mag_without_before(), MUTED_DEEP),
            Sweep::During => notes.add(tr::pb_mag_turn_slowly(), theme::TEXT),
            Sweep::After => {
                let (state, tone) = if session.end_verified {
                    (tr::pb_mag_end_verified(), SUCCESS_DEEP)
                } else {
                    (tr::pb_mag_end_unverified(), theme::WARNING)
                };
                let mut actions = vec![(
                    tr::pb_mag_again(),
                    Action::Confirm(pb::DeviceCommand::MagStart),
                )];
                if view.magnetic.is_some() {
                    actions.push((
                        tr::pb_end_calibration(),
                        Action::Send(pb::DeviceCommand::MagStop),
                    ));
                }
                let row = form::row(ui);
                let left = row.slot(u8::from(actions.len() > 1)).left();
                Setting::new(&tr::pb_mag_after(), &state)
                    .ink(tone)
                    .before(ui, row, left);
                ui.push_id("after", |ui| {
                    for reason in self.session_buttons(ui, service, view, session, row, &actions) {
                        notes.add(reason, MUTED_DEEP);
                    }
                });
                if session
                    .operation
                    .as_ref()
                    .is_some_and(|op| op.action == "save" && op.command_sent)
                {
                    notes.add(tr::pb_mag_save_sent(), MUTED_DEEP);
                } else {
                    notes.add(tr::pb_mag_nothing_saved(), theme::WARNING);
                }
                notes.add(tr::pb_mag_then_check(), MUTED_DEEP);
            }
        }
        details(&mut notes, session, false);
        notes.draw(ui);
    }

    /// No session yet: which device, whether its mounting can carry the
    /// guidance, and the button that opens one.
    fn intro(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
    ) -> f32 {
        let title = if prefs.device.id.is_empty() {
            tr::pb_no_device_selected()
        } else if prefs.device.name.is_empty() {
            prefs.device.id.clone()
        } else {
            prefs.device.name.clone()
        };
        let [open, mounting] = form::cells(ui);
        self.open_button(ui, prefs, service, view, &title, open);
        let mount = if coverage::proper(prefs.device.mounting) {
            mounting_words(prefs.device.mounting).join(" · ")
        } else {
            tr::pb_mounting_axes()
        };
        let check = tr::pb_mag_check_mounting();
        let [check] = Setting::new(&tr::pb_mounting(), &mount)
            .hint(&tr::pb_mag_headset_axes())
            .buttons(ui, mounting, [Button::new(&check)]);
        if check.clicked() {
            self.tab = Tab::Tracking;
        }
        form::end_group(ui);
        // Empty grid previews the axes. Only a live session supplies readings.
        sweep_view(ui, &coverage::Coverage::default().snapshot(), None, None);
        let bottom = ui.cursor().top();
        if let Some(device) = &view.magnetic {
            let name = if device.name.is_empty() {
                device.id.as_str()
            } else {
                device.name.as_str()
            };
            form::remark(ui, &tr::pb_mag_still_active(name), theme::WARNING);
        }
        introduction(ui);
        bottom
    }

    /// A closing, closed or failed session, and what it left the device in.
    fn ended(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
    ) {
        let row = form::row(ui);
        self.open_button(ui, prefs, service, view, &device_name(view), row);
        let mut notes = Notes::default();
        if view.phase == Phase::Stopping {
            notes.add(tr::pb_mag_closing(), theme::LABEL);
            notes.add(tr::pb_mag_closing_note(), MUTED_DEEP);
        } else if session.phase == pb::MagneticPhase::Failed {
            notes.add(tr::pb_mag_failed(), theme::WARNING);
        } else {
            notes.add(tr::pb_mag_closed(), theme::TEXT);
        }
        if let Some(error) = &session.last_error {
            notes.add(error.clone(), theme::WARNING);
        }
        if let Some(cleanup) = &session.cleanup {
            let message = if cleanup.outcome == pb::OperationOutcome::Succeeded {
                tr::pb_mag_cleanup_ended()
            } else {
                tr::pb_mag_cleanup_tried()
            };
            notes.add(message, theme::TEXT);
            std::mem::take(&mut notes).draw(ui);
            operation_lines(ui, cleanup);
        }
        if view.magnetic.is_some() {
            notes.add(tr::pb_mag_end_once_more(), theme::WARNING);
        }
        let units = unit(session.units);
        for sweep in Sweep::ALL {
            let snapshot = session.sweep(sweep);
            if snapshot.readings == 0 {
                continue;
            }
            let summary = tr::pb_mag_sweep_summary(
                CELLS,
                snapshot.covered(),
                snapshot
                    .spread
                    .map_or_else(|| "—".into(), |spread| format!("{:.1} %", spread * 100.)),
                match sweep {
                    Sweep::Before => tr::pb_mag_before(),
                    Sweep::During => tr::pb_mag_during(),
                    Sweep::After => tr::pb_mag_after(),
                },
            );
            let message = match snapshot.centre {
                Some(coverage::Centre::Fitted(point)) => format!(
                    "{summary} · {}",
                    tr::pb_mag_centre_suffix(format!("{:.1}{units}", length(point)))
                ),
                _ => summary,
            };
            notes.add(message, theme::TEXT);
        }
        details(&mut notes, session, true);
        notes.draw(ui);
    }

    fn open_button(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
        title: &str,
        cell: Cell,
    ) {
        let open = Command::Magnetic(prefs.device.clone());
        let refusal = open_refusal(prefs, view, &open);
        // The device is also named in the sensor selector. Explain a disabled
        // Open action here so the plot never moves as the selection changes.
        let (note, tone) = match &refusal {
            Some(reason) => (reason.as_str(), ACCENT_DEEP),
            None => (title, theme::LABEL),
        };
        let label = tr::pb_mag_open();
        let [button] = Setting::new(&tr::pb_mag_session(), note)
            .ink(tone)
            .hint(title)
            .buttons(
                ui,
                cell,
                [Button::primary(&label).enabled(refusal.is_none())],
            );
        if button.clicked() {
            self.send(service, open);
        }
    }

    /// The session's row where no sweep is under way.
    fn session_row(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: Option<&magnetic::Session>,
        (status, tone): (String, egui::Color32),
        actions: &[(String, Action)],
    ) {
        let row = form::row(ui);
        let left = row.slot(u8::from(actions.len() > 1)).left();
        Setting::new(&tr::pb_mag_session(), &status)
            .ink(tone)
            .before(ui, row, left);
        let mut notes = Notes::default();
        if let Some(session) = session {
            for reason in self.session_buttons(ui, service, view, session, row, actions) {
                notes.add(reason, MUTED_DEEP);
            }
        } else if Button::new(&tr::pb_close_session())
            .show(ui, row.slot(0), ui.id().with("magnetic-opening"))
            .clicked()
        {
            self.send(service, Command::Stop);
        }
        form::end_group(ui);
        notes.draw(ui);
    }

    /// The buttons of the open session at the end of its row. A command is
    /// disabled while the service would refuse it or the session's last
    /// operation is still running. Return each reason once so it can appear
    /// below the plot without shifting the target mid-sweep.
    fn session_buttons(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        row: Cell,
        actions: &[(String, Action)],
    ) -> Vec<String> {
        let Some(device) = view.device.clone() else {
            return Vec::new();
        };
        let running = session
            .operation
            .as_ref()
            .is_some_and(|operation| operation.outcome == pb::OperationOutcome::Running);
        let mut reasons = Vec::new();
        let id = ui.id().with("magnetic-session");
        for (slot, (label, action)) in (0u8..).zip(actions.iter().rev()) {
            let area = row.slot(slot);
            let (Action::Send(command) | Action::Confirm(command)) = action else {
                if Button::new(label).show(ui, area, id).clicked() {
                    self.send(service, Command::Stop);
                }
                continue;
            };
            let write = Command::Write(device.clone(), command.clone());
            let refusal = view
                .refusal(&write)
                .or_else(|| running.then(tr::pb_mag_waiting));
            if Button::primary(label)
                .enabled(refusal.is_none())
                .show(ui, area, id)
                .on_hover_text(super::command_label(command))
                .clicked()
            {
                if matches!(action, Action::Confirm(_)) {
                    self.confirmation = Some((device.clone(), command.clone()));
                } else {
                    self.send(service, write);
                }
            }
            if let Some(reason) = refusal
                && !reasons.contains(&reason)
            {
                reasons.push(reason);
            }
        }
        reasons
    }
}

/// Why the session cannot be opened, in the order a user would fix it.
fn open_refusal(prefs: &Preferences, view: &View, open: &Command) -> Option<String> {
    if prefs.device.id.is_empty() {
        return Some(tr::pb_mag_choose_sensor());
    }
    // `check` explains itself in English for any other caller; the page says
    // the same in the interface language.
    if magnetic::check(&prefs.device).is_err() {
        return Some(tr::pb_mag_mounting_first());
    }
    if let Err(error) = configuration(&prefs.device, false) {
        return Some(
            error
                .strip_prefix("invalid argument: ")
                .unwrap_or(&error)
                .to_owned(),
        );
    }
    view.refusal(open)
}

/// Which part of the session this is. It cannot be pressed.
fn stage_indicator(ui: &mut egui::Ui, area: egui::Rect, sweep: Sweep) {
    form::marks(
        ui,
        area,
        &[
            (sweep == Sweep::Before, tr::pb_mag_before()),
            (sweep == Sweep::During, tr::pb_mag_during()),
            (sweep == Sweep::After, tr::pb_mag_after()),
        ],
    );
}

fn introduction(ui: &mut egui::Ui) {
    let lines = [
        (tr::pb_mag_session(), tr::pb_mag_explain()),
        (tr::pb_listening_direction(), tr::pb_mag_explain_tracking()),
        (tr::pb_mag_during(), tr::pb_mag_explain_runs()),
        (tr::pb_saved_settings(), tr::pb_mag_explain_saving()),
        (tr::pb_mag_prepare(), tr::pb_mag_prepare_headset()),
        (tr::pb_mag_target(), tr::pb_mag_prepare_hands()),
        (tr::pb_mag_environment(), tr::pb_mag_prepare_distance()),
    ];
    let mut cells = form::many(ui, lines.len());
    ui.push_id("introduction", |ui| {
        for (name, line) in &lines {
            Setting::new(name, line).plain(ui, cells.next());
        }
    });
}

/// The grid and, beside it, how full it is, what to do next and what its
/// marks are.
fn sweep_view(
    ui: &mut egui::Ui,
    snapshot: &coverage::Snapshot,
    next: Option<coverage::Next>,
    session: Option<&magnetic::Session>,
) {
    let (plot, mut cells) = form::beside(ui, 3, Beside::Left(330.));
    let fill = egui::Rect::from_min_max(plot.min, plot.max - egui::vec2(1., 1.));
    ui.painter().rect_filled(fill, 0., theme::SURFACE);
    grid(ui, fill, snapshot, next.map(|n| n.cell));
    coverage_cell(ui, cells.next(), snapshot);
    target_cell(ui, cells.next(), snapshot, next, session.is_some());
    legend_cell(ui, cells.next(), session);
    form::end_group(ui);
}

/// How many directions have been read, and what the depth of a fill says.
fn coverage_cell(ui: &mut egui::Ui, cell: Cell, snapshot: &coverage::Snapshot) {
    const STEP: f32 = 22.;
    let end = cell.control().right();
    let y = cell.rect.center().y;
    let (most, least) = (format!("{FULL_AT}+"), "0");
    let ink = MUTED_DEEP;
    let right = end - form::text_width(ui, &most, LABEL_SIZE) - 8.;
    form::line(ui, egui::pos2(right + 8., y), 40., &most, LABEL_SIZE, ink);
    let density = egui::Rect::from_min_max(
        egui::pos2(right - 4. * STEP, y - 5.),
        egui::pos2(right, y + 5.),
    );
    let painter = ui.painter();
    for (i, count) in [0, 1, 3, u32::from(FULL_AT)].into_iter().enumerate() {
        let left = density.left() + at(i) * STEP;
        let step = density.with_min_x(left).with_max_x(left + STEP);
        painter.rect_filled(step, 0., self::fill(count));
    }
    let edge = egui::Stroke::new(1., theme::BORDER);
    painter.rect_stroke(density, 0., edge, egui::StrokeKind::Inside);
    let left = density.left() - 8. - form::text_width(ui, least, LABEL_SIZE);
    form::line(ui, egui::pos2(left, y), 40., least, LABEL_SIZE, ink);
    let coverage = tr::pb_mag_coverage(CELLS, snapshot.covered(), snapshot.readings);
    Setting::reading(&tr::pb_mag_directions(), &coverage)
        .hint(&tr::pb_mag_not_progress())
        .before(ui, cell, left);
}

/// The one line meant to be read at arm's length.
fn target_cell(
    ui: &mut egui::Ui,
    cell: Cell,
    snapshot: &coverage::Snapshot,
    next: Option<coverage::Next>,
    live: bool,
) {
    let name = tr::pb_mag_target();
    let Some(next) = next else {
        let (message, ink) = if !live {
            (tr::pb_mag_waiting_field(), MUTED_DEEP)
        } else if snapshot.complete() {
            (tr::pb_mag_every_direction(), SUCCESS_DEEP)
        } else {
            (tr::pb_mag_collecting(snapshot.readings), MUTED_DEEP)
        };
        Setting::reading(&name, &message).ink(ink).plain(ui, cell);
        return;
    };
    let text = next.instruction();
    let left = cell.rect.left() + form::INSET;
    let width = cell.control().right() - left;
    let top = cell.rect.top();
    form::line(
        ui,
        egui::pos2(left, top + 13.),
        width,
        &name,
        LABEL_SIZE,
        MUTED_DEEP,
    );
    let size = if form::text_width(ui, &text, INSTRUCTION_SIZE) > width {
        12.5
    } else {
        INSTRUCTION_SIZE
    };
    let at = egui::pos2(left, top + 38.);
    form::line(ui, at, width, &text, size, theme::INK);
    ui.interact(cell.rect, ui.id().with("next-motion"), egui::Sense::hover())
        .on_hover_text(text);
}

/// What the two marks on the grid are, over the latest telemetry.
fn legend_cell(ui: &mut egui::Ui, cell: Cell, session: Option<&magnetic::Session>) {
    let left = cell.rect.left() + form::INSET;
    let right = cell.control().right();
    let top = cell.rect.top();
    let mut x = left;
    for (title, solid) in [(tr::pb_mag_box(), false), (tr::pb_mag_point(), true)] {
        let y = top + 18.5;
        let side = if solid { MARKER } else { 11. };
        let square = egui::Rect::from_center_size(egui::pos2(x + 5.5, y), egui::Vec2::splat(side));
        let fill = if solid {
            theme::INK
        } else {
            egui::Color32::TRANSPARENT
        };
        let edge = egui::Stroke::new(1.5, theme::INK);
        ui.painter()
            .rect(square, 0., fill, edge, egui::StrokeKind::Inside);
        let at = egui::pos2(x + 18., y);
        let (end, _) = form::line(ui, at, right - at.x, &title, LABEL_SIZE, theme::TEXT);
        x = end + 20.;
    }
    let below = session.map_or_else(tr::pb_mag_follow, telemetry);
    let place = cell.rect.with_min_x(left).with_max_x(right);
    let cut = form::below(ui, place, &below, MUTED_DEEP);
    let mut hint = tr::pb_mag_marker();
    if cut {
        hint = format!("{below}\n{hint}");
    }
    ui.interact(cell.rect, ui.id().with("grid-legend"), egui::Sense::hover())
        .on_hover_text(hint);
}

fn readings(
    ui: &mut egui::Ui,
    snapshot: &coverage::Snapshot,
    units: Option<Units>,
    notes: &mut Notes,
) {
    let [spread, centre] = form::cells(ui);
    spread_cell(ui, spread, &tr::pb_mag_spread(), snapshot);
    let offset = centre_text(snapshot, units);
    Setting::reading(&tr::pb_mag_centre_title(), &offset).plain(ui, centre);
    if matches!(snapshot.centre, Some(coverage::Centre::Mean(_))) {
        notes.add(tr::pb_mag_no_centre(), ACCENT_DEEP);
    }
}

/// Sweeps over different sets of directions cannot be compared.
fn comparison(
    ui: &mut egui::Ui,
    before: &coverage::Snapshot,
    after: &coverage::Snapshot,
    units: Option<Units>,
    notes: &mut Notes,
) {
    if before.readings == 0 {
        readings(ui, after, units, notes);
        notes.add(tr::pb_mag_no_before(), MUTED_DEEP);
        return;
    }
    if !(before.complete() && after.complete()) {
        readings(ui, after, units, notes);
        notes.add(
            tr::pb_mag_compare_when(after.covered(), before.covered(), CELLS),
            MUTED_DEEP,
        );
        return;
    }
    let [first, second] = form::cells(ui);
    spread_cell(ui, first, &tr::pb_mag_spread_before(), before);
    spread_cell(ui, second, &tr::pb_mag_spread_after(), after);
    if let (Some(coverage::Centre::Fitted(was)), Some(coverage::Centre::Fitted(is))) =
        (before.centre, after.centre)
    {
        let change = tr::pb_mag_centre_change(
            format!("{:.1}{}", length(is), unit(units)),
            format!("{:.1}", length(was)),
        );
        let row = form::row(ui);
        Setting::new(&change, &tr::pb_mag_centres_note()).plain(ui, row);
    }
}

fn details(notes: &mut Notes, session: &magnetic::Session, show_values: bool) {
    if let Some(error) = &session.type_error {
        notes.add(tr::pb_mag_units_unavailable(error.as_str()), ACCENT_DEEP);
    }
    if session.overrun > 0 {
        notes.add(tr::pb_mag_dropped(session.overrun), ACCENT_DEEP);
    }
    if show_values {
        notes.add(telemetry(session), MUTED_DEEP);
    }
}

fn telemetry(session: &magnetic::Session) -> String {
    let mut parts = vec![format!("{:.1} Hz", session.statistics.actual_rate_hz)];
    if let Some(latest) = session.latest {
        parts.push(tr::pb_mag_latest(format!(
            "{:.1}{}",
            length(latest),
            unit(session.units)
        )));
    }
    if let Some(kind) = session.sensor_type {
        parts.push(tr::pb_mag_sensor_type(kind.to_string()));
    }
    if let Some(calsw) = session.calsw {
        parts.push(format!("CALSW {calsw}"));
    }
    parts.join(" · ")
}

fn device_name(view: &View) -> String {
    view.device
        .as_ref()
        .map_or_else(tr::pb_mag_no_device, |device| {
            if device.name.is_empty() {
                device.id.clone()
            } else {
                device.name.clone()
            }
        })
}

fn unit(units: Option<Units>) -> String {
    match units {
        Some(Units::Microtesla) => " µT".to_owned(),
        Some(Units::Counts) => format!(" {}", tr::pb_mag_counts()),
        None => String::new(),
    }
}

fn length(field: coverage::Field) -> f64 {
    field.iter().map(|value| value * value).sum::<f64>().sqrt()
}

/// Minutes and seconds.
fn clock(nanoseconds: u64) -> String {
    let seconds = nanoseconds / 1_000_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn centre_text(snapshot: &coverage::Snapshot, units: Option<Units>) -> String {
    match snapshot.centre {
        Some(coverage::Centre::Fitted(point)) => format!("{:.1}{}", length(point), unit(units)),
        _ => "—".to_owned(),
    }
}

/// The spread where another setting has its slider and number. The two
/// provisional thresholds are reference marks, not a verdict.
fn spread_cell(ui: &mut egui::Ui, cell: Cell, label: &str, snapshot: &coverage::Snapshot) {
    let control = cell.control();
    let hint = format!(
        "{} · {:.0} % / {:.0} %",
        tr::pb_mag_spread_hint(),
        LOW_SPREAD * 100.,
        HIGH_SPREAD * 100.
    );
    Setting::new(label, &tr::pb_mag_spread_hint())
        .hint(&hint)
        .before(ui, cell, control.left());
    let tone = snapshot.spread.map_or(MUTED_DEEP, spread_tone);
    let text = snapshot
        .spread
        .map_or_else(|| "—".into(), |s| format!("{:.1} %", s * 100.));
    let width = form::text_width(ui, &text, 12.);
    let at = egui::pos2(control.right() - width, control.center().y);
    form::line(ui, at, width + 1., &text, 12., tone);
    let rect = egui::Rect::from_min_max(
        egui::pos2(control.left(), control.center().y - 5.),
        egui::pos2(control.right() - 64., control.center().y + 5.),
    );
    ui.interact(
        control,
        ui.id().with(("spread-scale", label)),
        egui::Sense::hover(),
    )
    .on_hover_text(hint);
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::ZERO, theme::STAGE);
    let read = fraction(snapshot.spread.unwrap_or(0.) / SPREAD_SCALE);
    painter.rect_filled(
        rect.with_max_x(rect.left() + rect.width() * read),
        egui::CornerRadius::ZERO,
        theme::ACCENT_SOFT,
    );
    for threshold in [LOW_SPREAD, HIGH_SPREAD] {
        painter.vline(
            rect.left() + rect.width() * fraction(threshold / SPREAD_SCALE),
            rect.y_range(),
            egui::Stroke::new(1., MUTED_DEEP),
        );
    }
    painter.rect_stroke(
        rect,
        egui::CornerRadius::ZERO,
        egui::Stroke::new(1., theme::BORDER),
        egui::StrokeKind::Inside,
    );
}

fn spread_tone(spread: f64) -> egui::Color32 {
    if spread <= LOW_SPREAD {
        SUCCESS_DEEP
    } else if spread <= HIGH_SPREAD {
        theme::TEXT
    } else {
        ACCENT_DEEP
    }
}

/// A ratio clamped to the unit interval, as a drawing fraction.
#[allow(
    clippy::cast_possible_truncation,
    reason = "Clamped to 0..=1 first, where f32 keeps more precision than a pixel needs"
)]
fn fraction(ratio: f64) -> f32 {
    ratio.clamp(0.0, 1.0) as f32
}

#[allow(clippy::cast_precision_loss, reason = "Grid indices stay below 48")]
fn at(index: usize) -> f32 {
    index as f32
}

/// A cell's fill: the stage's own colour until read, then deepening toward
/// the accent with each reading up to [`FULL_AT`], and no further.
fn fill(held: u32) -> egui::Color32 {
    if held == 0 {
        return theme::STAGE;
    }
    let steps = u16::try_from(held).unwrap_or(u16::MAX).min(FULL_AT);
    theme::ACCENT_SOFT.lerp_to_gamma(theme::ACCENT, f32::from(steps) / f32::from(FULL_AT))
}

/// Where cell `index` is drawn in a grid occupying `area`.
fn cell_rect(area: egui::Rect, index: usize) -> egui::Rect {
    let size = egui::vec2(area.width() / at(COLUMNS), area.height() / at(ROWS));
    egui::Rect::from_min_size(
        area.min + egui::vec2(size.x * at(index % COLUMNS), size.y * at(index / COLUMNS)),
        size,
    )
}

/// Where a [`coverage::place`] is drawn in a grid occupying `area`.
fn marker(area: egui::Rect, place: [f64; 2]) -> egui::Pos2 {
    let [column, row] = place;
    egui::pos2(
        area.left() + area.width() * fraction(column / f64::from(at(COLUMNS))),
        area.top() + area.height() * fraction(row / f64::from(at(ROWS))),
    )
}

/// One sweep's grid: cells filled by readings, the target outlined, and the
/// latest reading marked where it falls.
///
/// Square cells with square corners, as everything in `theme.rs` is. Lines in
/// three weights, as the floor grid: the cells' own, the forward column and
/// the horizon heavier, and the frame in the border colour.
fn grid(ui: &egui::Ui, plot: egui::Rect, snapshot: &coverage::Snapshot, target: Option<usize>) {
    let cell = ((plot.width() - ROW_LABELS - 16.) / at(COLUMNS))
        .floor()
        .clamp(12., 31.);
    let size = egui::vec2(
        ROW_LABELS + cell * at(COLUMNS),
        EDGE + cell * at(ROWS) + COLUMN_LABELS,
    );
    let rect = egui::Rect::from_center_size(plot.center(), size);
    let area = egui::Rect::from_min_size(
        egui::pos2(rect.left() + ROW_LABELS, rect.top() + EDGE),
        egui::vec2(cell * at(COLUMNS), cell * at(ROWS)),
    );
    let painter = ui.painter_at(plot);
    for (index, &held) in snapshot.counts.iter().enumerate() {
        painter.rect_filled(cell_rect(area, index), egui::CornerRadius::ZERO, fill(held));
    }
    let line =
        theme::BORDER.lerp_to_gamma(theme::MUTED, crate::scene3d::params::FLOOR_GRID_CONTRAST);
    for column in (1..COLUMNS).filter(|&column| column != COLUMNS / 2) {
        painter.vline(
            area.left() + cell * at(column),
            area.y_range(),
            egui::Stroke::new(1., line),
        );
    }
    for row in (1..ROWS).filter(|&row| row != ROWS / 2) {
        painter.hline(
            area.x_range(),
            area.top() + cell * at(row),
            egui::Stroke::new(1., line),
        );
    }
    painter.vline(
        area.center().x,
        area.y_range(),
        egui::Stroke::new(1., MUTED_DEEP),
    );
    painter.hline(
        area.x_range(),
        area.center().y,
        egui::Stroke::new(1., MUTED_DEEP),
    );
    painter.rect_stroke(
        area,
        egui::CornerRadius::ZERO,
        egui::Stroke::new(1., theme::BORDER),
        egui::StrokeKind::Outside,
    );
    if let Some(target) = target {
        painter.rect_stroke(
            cell_rect(area, target),
            egui::CornerRadius::ZERO,
            egui::Stroke::new(2., theme::INK),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(place) = snapshot.latest {
        painter.rect(
            egui::Rect::from_center_size(marker(area, place), egui::Vec2::splat(MARKER)),
            egui::CornerRadius::ZERO,
            theme::INK,
            egui::Stroke::new(1., theme::SURFACE),
            egui::StrokeKind::Outside,
        );
    }
    // Both axes are labelled at their lines: rows at the elevations between
    // them, columns at the directions.
    let font = egui::FontId::proportional(LABEL_SIZE);
    for (line, label) in ["+90°", "+30°", "0°", "−30°", "−90°"]
        .into_iter()
        .enumerate()
    {
        painter.text(
            egui::pos2(area.left() - 8., area.top() + cell * at(line)),
            egui::Align2::RIGHT_CENTER,
            label,
            font.clone(),
            MUTED_DEEP,
        );
    }
    let below = area.bottom() + 4.;
    for (column, label, anchor) in [
        (0, tr::pb_mag_back(), egui::Align2::LEFT_TOP),
        (COLUMNS / 4, tr::pb_mag_left(), egui::Align2::CENTER_TOP),
        (COLUMNS / 2, tr::pb_mag_forward(), egui::Align2::CENTER_TOP),
        (
            COLUMNS * 3 / 4,
            tr::pb_mag_right(),
            egui::Align2::CENTER_TOP,
        ),
        (COLUMNS, tr::pb_mag_back(), egui::Align2::RIGHT_TOP),
    ] {
        painter.text(
            egui::pos2(area.left() + cell * at(column), below),
            anchor,
            label,
            font.clone(),
            MUTED_DEEP,
        );
    }
}

#[cfg(test)]
#[path = "calibration_tests.rs"]
mod tests;
