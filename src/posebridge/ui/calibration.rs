//! The magnetic calibration page: one `PoseBridge` magnetic session in the
//! stages `docs/POSEBRIDGE-MAGNETIC.md` walks through, the coverage grid each
//! sweep is steered by, and the three commands a session takes.
//!
//! Every number drawn here is the player's own reading of the field the sensor
//! reports, never a verdict on the sensor's calibration. Nothing here reaches
//! the listener or a renderer, and drawing the page opens nothing: a session
//! starts from its own button.
use super::{
    Command, Panel, Phase, Preferences, Service, Style, Tab, View, configuration, egui,
    mounting_words, operation_lines, pb, rows, ui_kit,
};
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

impl Panel {
    pub(super) fn calibration(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
        bar: &mut rows::Rows,
    ) {
        let stage = Stage::of(view);
        let session = view.magnetic_session.as_ref();
        if let (Some(sweep), Some(session)) = (stage.sweep(), session) {
            let header = bar.full(ui);
            let disabled = self.sweep_header(ui, service, view, session, sweep, header);
            let instruction = bar.full(ui);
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
            rows::text(ui, instruction, &text, tone);
            let snapshot = session.sweep(sweep);
            let next = self.instruction.hold(sweep, snapshot, Instant::now());
            sweep_view(ui, snapshot, next, Some(session));
            if sweep == Sweep::After {
                comparison(ui, session.sweep(Sweep::Before), snapshot, session.units);
            } else {
                readings(ui, snapshot, session.units);
            }
            for message in disabled {
                note(ui, &message, MUTED_DEEP);
            }
            self.sweep_notes(ui, service, view, session, sweep);
            return;
        }
        self.instruction = Instruction::default();
        match (stage, session) {
            (Stage::External, Some(session)) => {
                let line = bar.full(ui);
                let body = rows::label(ui, line, &tr::pb_mag_session());
                let [status, buttons] = rows::at(ui, body, rows::Columns::new(line).actions_start);
                rows::text(ui, status, &tr::pb_mag_external(), theme::WARNING);
                for reason in self.session_buttons(
                    ui,
                    service,
                    view,
                    session,
                    buttons,
                    &[
                        (
                            tr::pb_end_calibration(),
                            Action::Send(pb::DeviceCommand::MagStop),
                        ),
                        (tr::pb_close_session(), Action::Close),
                    ],
                ) {
                    note(ui, &reason, MUTED_DEEP);
                }
                note(ui, &tr::pb_mag_external_note(), theme::WARNING);
                note(ui, &tr::pb_mag_external_end(), theme::WARNING);
                details(ui, session, true);
            }
            (Stage::Ended, Some(session)) => self.ended(ui, prefs, service, view, session),
            (Stage::Opening, _) => {
                let line = bar.full(ui);
                let body = rows::label(ui, line, &tr::pb_mag_session());
                let [opening, close] = rows::at(ui, body, rows::Columns::new(line).actions_mid);
                rows::text(
                    ui,
                    opening,
                    &format!("{} · {}", device_name(view), tr::pb_mag_opening()),
                    MUTED_DEEP,
                );
                if rows::action(ui, close, &tr::pb_close_session(), Style::Plain, true).clicked() {
                    self.send(service, Command::Stop);
                }
            }
            _ => self.intro(ui, prefs, service, view, bar),
        }
    }

    /// The highlighted stage follows sensor readback. Only the adjacent
    /// command buttons can start a transition.
    fn sweep_header(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        sweep: Sweep,
        line: egui::Rect,
    ) -> Vec<String> {
        let columns = rows::Columns::new(line);
        let body = rows::label(ui, line, &tr::pb_mag_session());
        let [phases, rest] = rows::at(ui, body, columns.control_end);
        stage_indicator(ui, phases, sweep);
        let [status, buttons] = rows::at(ui, rest, columns.actions_start);
        let description = match sweep {
            Sweep::Before => tr::pb_mag_reading(),
            Sweep::During => match session.phase {
                pb::MagneticPhase::Starting => tr::pb_mag_starting(),
                pb::MagneticPhase::Stopping => tr::pb_mag_ending(),
                _ => tr::pb_mag_calibrating(),
            },
            Sweep::After => tr::pb_mag_sweep_again(),
        };
        let name = device_name(view);
        let time = clock(session.statistics.elapsed_ns);
        let caption = if sweep == Sweep::During && session.phase != pb::MagneticPhase::Starting {
            if status.width() < 160. {
                time
            } else {
                format!("{time} · {name}")
            }
        } else {
            name
        };
        rows::text(
            ui,
            status,
            &caption,
            if sweep == Sweep::During {
                theme::WARNING
            } else {
                theme::LABEL
            },
        )
        .on_hover_text(format!("{} · {description}", device_name(view)));
        match sweep {
            Sweep::Before => self.session_buttons(
                ui,
                service,
                view,
                session,
                buttons,
                &[
                    (
                        tr::pb_mag_start(),
                        Action::Confirm(pb::DeviceCommand::MagStart),
                    ),
                    (tr::pb_close_session(), Action::Close),
                ],
            ),
            Sweep::During => self.session_buttons(
                ui,
                service,
                view,
                session,
                buttons,
                &[(
                    tr::pb_end_calibration(),
                    Action::Send(pb::DeviceCommand::MagStop),
                )],
            ),
            Sweep::After => self.session_buttons(
                ui,
                service,
                view,
                session,
                buttons,
                &[
                    (
                        if buttons.width() < 200. {
                            tr::pb_mag_save_short()
                        } else {
                            tr::pb_mag_save()
                        },
                        Action::Confirm(pb::DeviceCommand::Save),
                    ),
                    (tr::pb_close_session(), Action::Close),
                ],
            ),
        }
    }

    fn sweep_notes(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        sweep: Sweep,
    ) {
        if !session.active
            && !matches!(
                session.phase,
                pb::MagneticPhase::Starting
                    | pb::MagneticPhase::Stopping
                    | pb::MagneticPhase::Saving
            )
        {
            note(ui, &tr::pb_mag_no_fresh(), theme::WARNING);
        }
        match sweep {
            Sweep::Before => note(ui, &tr::pb_mag_without_before(), MUTED_DEEP),
            Sweep::During => note(ui, &tr::pb_mag_turn_slowly(), theme::TEXT),
            Sweep::After => {
                let line = rows::band(ui, ui_kit::table::HEADER);
                let [state, buttons] = rows::at(ui, line, rows::Columns::new(line).actions_start);
                if session.end_verified {
                    rows::text(ui, state, &tr::pb_mag_end_verified(), SUCCESS_DEEP);
                } else {
                    rows::text(ui, state, &tr::pb_mag_end_unverified(), theme::WARNING);
                }
                let mut actions = vec![(
                    tr::pb_mag_again(),
                    Action::Confirm(pb::DeviceCommand::MagStart),
                )];
                if view.magnetic.is_some() {
                    actions.insert(
                        0,
                        (
                            tr::pb_end_calibration(),
                            Action::Send(pb::DeviceCommand::MagStop),
                        ),
                    );
                }
                for reason in self.session_buttons(ui, service, view, session, buttons, &actions) {
                    note(ui, &reason, MUTED_DEEP);
                }
                if session
                    .operation
                    .as_ref()
                    .is_some_and(|op| op.action == "save" && op.command_sent)
                {
                    note(ui, &tr::pb_mag_save_sent(), MUTED_DEEP);
                } else {
                    note(ui, &tr::pb_mag_nothing_saved(), theme::WARNING);
                }
                note(ui, &tr::pb_mag_then_check(), MUTED_DEEP);
            }
        }
        if let Some(operation) = &session.operation {
            operation_lines(ui, operation);
        }
        details(ui, session, false);
    }

    /// No session yet: which device, whether its mounting can carry the
    /// guidance, and the button that opens one.
    fn intro(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
        bar: &mut rows::Rows,
    ) {
        let title = if prefs.device.id.is_empty() {
            tr::pb_no_device_selected()
        } else if prefs.device.name.is_empty() {
            prefs.device.id.clone()
        } else {
            prefs.device.name.clone()
        };
        let row = bar.full(ui);
        self.open_button(ui, prefs, service, view, &title, row);
        let cell = bar.row(ui, &tr::pb_mag_intro_title());
        let [axes, check] = rows::at(ui, cell, rows::Columns::new(ui.max_rect()).actions_start);
        let mount = if coverage::proper(prefs.device.mounting) {
            tr::pb_mag_mounting(mounting_words(prefs.device.mounting).join(" · "))
        } else {
            tr::pb_mounting_axes()
        };
        rows::text(ui, axes, &mount, theme::TEXT).on_hover_text(tr::pb_mag_headset_axes());
        if rows::action(ui, check, &tr::pb_mag_check_mounting(), Style::Plain, true).clicked() {
            self.tab = Tab::Tracking;
        }
        // Empty grid previews the axes. Only a live session supplies readings.
        sweep_view(ui, &coverage::Coverage::default().snapshot(), None, None);
        if let Some(device) = &view.magnetic {
            note(
                ui,
                &tr::pb_mag_still_active(if device.name.is_empty() {
                    device.id.as_str()
                } else {
                    device.name.as_str()
                }),
                theme::WARNING,
            );
        }
        introduction(ui);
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
        if view.phase == Phase::Stopping {
            note(ui, &tr::pb_mag_closing(), theme::LABEL);
            note(ui, &tr::pb_mag_closing_note(), MUTED_DEEP);
        } else if session.phase == pb::MagneticPhase::Failed {
            note(ui, &tr::pb_mag_failed(), theme::WARNING);
        } else {
            note(ui, &tr::pb_mag_closed(), theme::TEXT);
        }
        if let Some(error) = &session.last_error {
            note(ui, error, theme::WARNING);
        }
        if let Some(cleanup) = &session.cleanup {
            let message = if cleanup.outcome == pb::OperationOutcome::Succeeded {
                tr::pb_mag_cleanup_ended()
            } else {
                tr::pb_mag_cleanup_tried()
            };
            note(ui, &message, theme::TEXT);
            operation_lines(ui, cleanup);
        }
        if view.magnetic.is_some() {
            note(ui, &tr::pb_mag_end_once_more(), theme::WARNING);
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
            note(ui, &message, theme::TEXT);
        }
        details(ui, session, true);
        let row = rows::band(ui, ui_kit::table::HEADER);
        self.open_button(ui, prefs, service, view, &device_name(view), row);
    }

    fn open_button(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
        title: &str,
        row: egui::Rect,
    ) {
        let open = Command::Magnetic(prefs.device.clone());
        let refusal = open_refusal(prefs, view, &open);
        let body = rows::label(ui, row, &tr::pb_mag_session());
        let [device, button] = rows::at(ui, body, rows::Columns::new(row).actions_start);
        // The device is also named in the sensor selector. Explain a disabled
        // Open action here so the plot never moves as the selection changes.
        if let Some(reason) = &refusal {
            rows::text(ui, device, reason, ACCENT_DEEP).on_hover_text(title);
        } else {
            rows::text(ui, device, title, theme::TEXT);
        }
        if rows::action(
            ui,
            button,
            &tr::pb_mag_open(),
            Style::Primary,
            refusal.is_none(),
        )
        .clicked()
        {
            self.send(service, open);
        }
    }

    /// One row of buttons for the open session. A command is disabled while
    /// the service would refuse it or the session's last operation is still
    /// running. Return each reason once so it can appear below the plot
    /// without shifting the target mid-sweep.
    fn session_buttons(
        &mut self,
        ui: &mut egui::Ui,
        service: &Service,
        view: &View,
        session: &magnetic::Session,
        cell: egui::Rect,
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
        for (i, (label, action)) in actions.iter().enumerate() {
            let button = rows::part(cell, i, actions.len());
            if i > 0 {
                rows::at(ui, button, button.left());
            }
            let (Action::Send(command) | Action::Confirm(command)) = action else {
                if rows::action(ui, button, label, Style::Plain, true).clicked() {
                    self.send(service, Command::Stop);
                }
                continue;
            };
            let write = Command::Write(device.clone(), command.clone());
            let refusal = view
                .refusal(&write)
                .or_else(|| running.then(tr::pb_mag_waiting));
            if rows::action(ui, button, label, Style::Primary, refusal.is_none())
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

fn stage_indicator(ui: &mut egui::Ui, phases: egui::Rect, sweep: Sweep) {
    let stages = [
        (Sweep::Before, tr::pb_mag_before()),
        (Sweep::During, tr::pb_mag_during()),
        (Sweep::After, tr::pb_mag_after()),
    ];
    for ((key, label), cell) in stages.into_iter().zip(rows::thirds(ui, phases)) {
        if key == sweep {
            let fill = cell
                .with_max_x(cell.right() - 1.)
                .with_max_y(cell.bottom() - 1.);
            ui.painter().rect_filled(fill, 0., theme::ACCENT_SOFT);
            ui.painter()
                .rect_filled(fill.with_min_y(fill.bottom() - 2.), 0., theme::ACCENT);
        }
        rows::text(
            ui,
            cell,
            &label,
            if key == sweep {
                theme::ACCENT_TEXT
            } else {
                MUTED_DEEP
            },
        );
    }
}

fn note(ui: &mut egui::Ui, text: &str, tone: egui::Color32) {
    let line = rows::band(ui, ui_kit::table::HEADER);
    rows::text(ui, line, text, tone);
}

fn introduction(ui: &mut egui::Ui) {
    let mut grid = rows::Rows::default();
    for (name, line) in [
        (tr::pb_mag_session(), tr::pb_mag_explain()),
        (tr::pb_listening_direction(), tr::pb_mag_explain_tracking()),
        (tr::pb_mag_during(), tr::pb_mag_explain_runs()),
        (tr::pb_saved_settings(), tr::pb_mag_explain_saving()),
        (tr::pb_mag_prepare(), tr::pb_mag_prepare_headset()),
        (tr::pb_mag_target(), tr::pb_mag_prepare_hands()),
        (tr::pb_mag_environment(), tr::pb_mag_prepare_distance()),
    ] {
        let cell = grid.row(ui, &name);
        rows::text(ui, cell, &line, theme::TEXT_SECONDARY);
    }
}

fn sweep_view(
    ui: &mut egui::Ui,
    snapshot: &coverage::Snapshot,
    next: Option<coverage::Next>,
    session: Option<&magnetic::Session>,
) {
    let strip = rows::band(ui, 3. * ui_kit::NAV_CELL_HEIGHT);
    let cols = rows::Columns::new(strip);
    let [guide, rest] = rows::at(ui, strip, cols.name_end);
    let [plot, legend] = rows::at(ui, rest, cols.actions_start);
    let painter = ui.painter_at(plot);
    painter.rect_filled(plot.shrink(1.), 0., theme::SURFACE);
    grid(ui, plot, snapshot, next.map(|n| n.cell));
    draw_legend(&mut rows::child(ui, legend), session);
    let ui = &mut rows::child(ui, guide);
    let title = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    let coverage = tr::pb_mag_coverage(CELLS, snapshot.covered(), snapshot.readings);
    let name = title.with_max_y(title.top() + 22.);
    rows::text(ui, name, &tr::pb_mag_directions(), MUTED_DEEP);
    rows::text(ui, title.with_min_y(name.bottom()), &coverage, theme::TEXT)
        .on_hover_text(tr::pb_mag_not_progress());
    let target = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    let caption = target.with_max_y(target.top() + 20.);
    rows::text(ui, caption, &tr::pb_mag_target(), MUTED_DEEP);
    let action = target
        .with_min_y(caption.bottom())
        .shrink2(egui::vec2(10., 2.));
    if let Some(next) = next {
        let text = next.instruction();
        let painter = ui.painter_at(action);
        let layout = |size| {
            painter.layout(
                text.clone(),
                egui::FontId::proportional(size),
                theme::INK,
                action.width(),
            )
        };
        let mut galley = layout(INSTRUCTION_SIZE);
        if galley.mesh_bounds.height() > action.height() {
            galley = layout(12.5);
        }
        let pos = egui::pos2(action.left(), rows::text_top(action, &galley));
        painter.galley(pos, galley, theme::INK);
        ui.interact(action, ui.next_auto_id(), egui::Sense::hover())
            .on_hover_text(text);
    } else {
        let message = if session.is_none() {
            tr::pb_mag_waiting_field()
        } else if snapshot.complete() {
            tr::pb_mag_every_direction()
        } else {
            tr::pb_mag_collecting(snapshot.readings)
        };
        rows::text(
            ui,
            target.with_min_y(caption.bottom()),
            &message,
            if snapshot.complete() {
                SUCCESS_DEEP
            } else {
                MUTED_DEEP
            },
        );
    }
    let scale = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    let density = scale.shrink2(egui::vec2(28., (scale.height() - 7.) / 2.));
    let painter = ui.painter();
    for (i, count) in [0, 1, 3, u32::from(FULL_AT)].into_iter().enumerate() {
        painter.rect_filled(rows::part(density, i, 4), 0., fill(count));
    }
    painter.rect_stroke(
        density,
        0.,
        egui::Stroke::new(1., theme::BORDER),
        egui::StrokeKind::Inside,
    );
    rows::text(ui, scale.with_max_x(density.left()), "0", MUTED_DEEP);
    rows::text(
        ui,
        scale.with_min_x(density.right()),
        &format!("{FULL_AT}+"),
        MUTED_DEEP,
    );
}

fn draw_legend(ui: &mut egui::Ui, session: Option<&magnetic::Session>) {
    let caption = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    let [frame, point] = super::stack(caption);
    for (rect, title, solid) in [
        (frame, tr::pb_mag_box(), false),
        (point, tr::pb_mag_point(), true),
    ] {
        let square = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 13., rect.center().y),
            egui::Vec2::splat(if solid { MARKER } else { 11. }),
        );
        ui.painter().rect(
            square,
            0.,
            if solid {
                theme::INK
            } else {
                egui::Color32::TRANSPARENT
            },
            egui::Stroke::new(1.5, theme::INK),
            egui::StrokeKind::Inside,
        );
        rows::text(ui, rect.with_min_x(rect.left() + 16.), &title, MUTED_DEEP)
            .on_hover_text(tr::pb_mag_marker());
    }
    let desc = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    rows::text(ui, desc, &tr::pb_mag_follow(), theme::TEXT).on_hover_text(tr::pb_mag_marker());
    let data = rows::band(ui, ui_kit::NAV_CELL_HEIGHT);
    if let Some(session) = session {
        rows::text(ui, data, &telemetry(session), MUTED_DEEP);
    } else {
        rows::text(ui, data, &tr::pb_mag_not_progress(), MUTED_DEEP);
    }
}

fn readings(ui: &mut egui::Ui, snapshot: &coverage::Snapshot, units: Option<Units>) {
    spread_row(ui, &tr::pb_mag_spread(), snapshot, units);
    if matches!(snapshot.centre, Some(coverage::Centre::Mean(_))) {
        note(ui, &tr::pb_mag_no_centre(), ACCENT_DEEP);
    }
}

/// Sweeps over different sets of directions cannot be compared.
fn comparison(
    ui: &mut egui::Ui,
    before: &coverage::Snapshot,
    after: &coverage::Snapshot,
    units: Option<Units>,
) {
    if before.readings == 0 {
        readings(ui, after, units);
        note(ui, &tr::pb_mag_no_before(), MUTED_DEEP);
        return;
    }
    if !(before.complete() && after.complete()) {
        readings(ui, after, units);
        note(
            ui,
            &tr::pb_mag_compare_when(after.covered(), before.covered(), CELLS),
            MUTED_DEEP,
        );
        return;
    }
    spread_row(ui, &tr::pb_mag_spread_before(), before, units);
    spread_row(ui, &tr::pb_mag_spread_after(), after, units);
    if let (Some(coverage::Centre::Fitted(was)), Some(coverage::Centre::Fitted(is))) =
        (before.centre, after.centre)
    {
        let label = tr::pb_mag_centre_change(
            format!("{:.1}{}", length(is), unit(units)),
            format!("{:.1}", length(was)),
        );
        note(ui, &label, theme::TEXT);
        note(ui, &tr::pb_mag_centres_note(), MUTED_DEEP);
    }
}

fn details(ui: &mut egui::Ui, session: &magnetic::Session, show_values: bool) {
    if let Some(error) = &session.type_error {
        note(
            ui,
            &tr::pb_mag_units_unavailable(error.as_str()),
            ACCENT_DEEP,
        );
    }
    if session.overrun > 0 {
        note(ui, &tr::pb_mag_dropped(session.overrun), ACCENT_DEEP);
    }
    if show_values {
        note(ui, &telemetry(session), MUTED_DEEP);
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

fn spread_row(ui: &mut egui::Ui, label: &str, snapshot: &coverage::Snapshot, units: Option<Units>) {
    let line = rows::band(ui, ui_kit::table::height(0));
    let cols = rows::Columns::new(line);
    let body = rows::label(ui, line, label);
    let [scale, rest] = rows::at(ui, body, cols.control_mid);
    let [number, rest] = rows::at(ui, rest, cols.control_end);
    let [note, centre] = rows::at(ui, rest, cols.actions_start);
    let [value, thresholds] = rows::cut(ui, number, (number.width() * 0.46).round());
    let tone = snapshot.spread.map_or(MUTED_DEEP, spread_tone);
    let text = snapshot
        .spread
        .map_or_else(|| "—".into(), |s| format!("{:.1} %", s * 100.));
    rows::text(ui, value, &text, tone);
    rows::text(
        ui,
        thresholds,
        &format!("{:.0}% / {:.0}%", LOW_SPREAD * 100., HIGH_SPREAD * 100.),
        MUTED_DEEP,
    );
    if note.width() > 125. {
        rows::text(ui, note, &tr::pb_mag_spread_hint(), MUTED_DEEP);
    }
    let offset = match snapshot.centre {
        Some(coverage::Centre::Fitted(point)) => format!("{:.1}{}", length(point), unit(units)),
        _ => "—".to_owned(),
    };
    rows::text(ui, centre, &tr::pb_mag_centre(offset), theme::TEXT);
    spread_scale(ui, scale, snapshot.spread);
}

/// The two provisional thresholds are reference marks, not a verdict.
fn spread_scale(ui: &mut egui::Ui, cell: egui::Rect, spread: Option<f64>) {
    let rect =
        egui::Rect::from_center_size(cell.center(), egui::vec2((cell.width() - 20.).max(1.), 10.));
    ui.interact(
        cell,
        ui.next_auto_id().with("spread-scale"),
        egui::Sense::hover(),
    )
    .on_hover_text(tr::pb_mag_spread_hint());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::ZERO, theme::STAGE);
    painter.rect_filled(
        egui::Rect::from_min_max(
            rect.min,
            egui::pos2(
                rect.left() + rect.width() * fraction(spread.unwrap_or(0.) / SPREAD_SCALE),
                rect.bottom(),
            ),
        ),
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
