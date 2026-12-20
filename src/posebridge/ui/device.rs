use super::{
    Command, Panel, Phase, Preferences, Service, Settings, Style, Tab, Transport, View, axis_name,
    command_effect, command_label, configuration, egui, enhanced_profile, format_label,
    operation_result, pb, rows, theme,
};
use crate::i18n::tr;
use crate::posebridge::Input;

impl Panel {
    pub(super) fn sync_settings(&mut self, prefs: &mut Preferences, view: &View) {
        let device = (prefs.device.transport, prefs.device.id.clone());
        if self.settings_device.as_ref() != Some(&device) {
            self.settings_device = Some(device);
            self.baseline = None;
            self.observation = None;
            self.draft = Settings::default();
            self.prepare_stream = false;
            self.prepare_request = None;
            self.confirmation = None;
        }
        let Some(current) = Self::current_settings(prefs, view) else {
            return;
        };
        let stamp = (
            prefs.device.id.clone(),
            view.snapshot
                .as_ref()
                .and_then(|s| s.descriptor.device.observed_unix_ms),
        );
        let applied = view
            .apply
            .as_ref()
            .is_some_and(|a| a.complete && a.target == current);
        // Completion may arrive after this readback timestamp was already drawn.
        // A previous successful operation cannot authorize a newly staged preset.
        if applied && self.prepare_stream && self.prepare_request == Some(view.request) {
            prefs.device.input = Input::Automatic;
            self.prepare_stream = false;
            self.prepare_request = None;
        }
        if self.observation.as_ref() == Some(&stamp) {
            return;
        }
        if self.baseline.is_none_or(|before| before == self.draft) || applied {
            self.draft = current;
        }
        self.baseline = Some(current);
        self.observation = Some(stamp);
    }

    fn current_settings(prefs: &Preferences, view: &View) -> Option<Settings> {
        view.device
            .as_ref()
            .filter(|d| d.id == prefs.device.id && d.transport == prefs.device.transport)?;
        Settings::observed(&view.snapshot.as_ref()?.descriptor.device)
    }

    pub(super) fn connection_bar(
        &mut self,
        ui: &mut egui::Ui,
        cells: [egui::Rect; 3],
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
        enabled: bool,
    ) {
        let [picker, scan, connect] = cells;
        let idle = !view.phase.busy() && view.magnetic.is_none();
        let transport = prefs.device.transport;
        let name = if prefs.device.id.is_empty() {
            tr::pb_choose_device()
        } else if prefs.device.name.is_empty() {
            prefs.device.id.clone()
        } else {
            prefs.device.name.clone()
        };
        let trigger = rows::menu(ui, picker, "posebridge-device", &name, idle);
        if idle {
            egui::Popup::menu(&trigger).show(|ui| {
                ui.set_max_width(450.);
                for d in &view.devices {
                    let kind = if d.transport == pb::TransportKind::Ble {
                        Transport::Ble
                    } else {
                        Transport::Usb
                    };
                    if kind == transport
                        && ui
                            .selectable_label(
                                prefs.device.id == d.id,
                                format!("{} · {}", d.name, d.id),
                            )
                            .clicked()
                    {
                        prefs.select(kind, d.id.clone(), d.name.clone());
                    }
                }
                for d in prefs
                    .remembered
                    .clone()
                    .into_iter()
                    .filter(|d| d.transport == transport)
                {
                    if ui
                        .selectable_label(prefs.device.id == d.id, tr::pb_remembered(d.id.as_str()))
                        .clicked()
                    {
                        prefs.select(d.transport, d.id, d.name);
                    }
                }
                if ui.button(tr::pb_tab_device()).clicked() {
                    self.tab = Tab::Device;
                }
            });
        }
        if let Some(device) = &view.magnetic {
            let end = Command::Write(device.clone(), pb::DeviceCommand::MagStop);
            if rows::action(
                ui,
                scan,
                &tr::pb_end_calibration(),
                Style::Primary,
                view.admits(&end),
            )
            .clicked()
            {
                self.send(service, end);
            }
        } else if rows::action(ui, scan, &tr::pb_scan(), Style::Plain, idle).clicked() {
            self.send(service, Command::Scan(transport));
        }
        if view.phase.busy() {
            self.stop_button(ui, connect, service, view);
        } else if rows::action(
            ui,
            connect,
            &tr::pb_connect(),
            Style::Primary,
            enabled && idle && configuration(&prefs.device, true).is_ok(),
        )
        .clicked()
        {
            prefs.remember();
            self.send(service, Command::Connect(prefs.device.clone()));
        }
    }

    pub(super) fn stop_button(
        &mut self,
        ui: &mut egui::Ui,
        cell: egui::Rect,
        service: &Service,
        view: &View,
    ) {
        let label = match view.phase {
            Phase::Tracking => tr::pb_disconnect(),
            Phase::Magnetic => tr::pb_close_session(),
            _ => tr::pb_cancel_operation(),
        };
        if rows::action(
            ui,
            cell,
            &label,
            Style::Plain,
            view.phase != Phase::Stopping,
        )
        .clicked()
        {
            self.send(service, Command::Stop);
        }
    }

    pub(super) fn device(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
    ) {
        let mut grid = rows::Rows::default();
        let editable = !view.phase.busy() && view.magnetic.is_none();
        let cell = grid.row(ui, &tr::pb_connection());
        let [options, detail] = rows::split(ui, cell);
        let mut transport = prefs.device.transport;
        if rows::choices(
            ui,
            options,
            "device-transport",
            &mut transport,
            &[
                (Transport::Ble, tr::pb_bluetooth()),
                (Transport::Usb, tr::pb_usb()),
            ],
            editable,
        ) {
            prefs.select(transport, String::new(), String::new());
            self.sync_settings(prefs, view);
        }
        match transport {
            Transport::Usb => {
                let [label, baud] =
                    rows::at(ui, detail, rows::Columns::new(ui.max_rect()).actions_mid);
                rows::text(ui, label, &tr::pb_baud(), theme::LABEL);
                let mut editor = rows::child(ui, baud);
                if !editable {
                    editor.disable();
                }
                editor.put(
                    baud.shrink2(egui::vec2(4., 3.)),
                    egui::DragValue::new(&mut prefs.device.baud).range(1..=921_600),
                );
            }
            #[cfg(target_os = "windows")]
            Transport::Ble => {
                let [note, toggle] =
                    rows::at(ui, detail, rows::Columns::new(ui.max_rect()).actions_mid);
                rows::text(ui, note, &tr::pb_ble_throughput(), theme::LABEL);
                let mut inner = rows::child(ui, toggle);
                if !editable {
                    inner.disable();
                }
                rows::boolean(&mut inner, toggle, &mut prefs.device.throughput);
            }
            #[cfg(not(target_os = "windows"))]
            Transport::Ble => {
                rows::text(ui, detail, &tr::pb_next_connection(), theme::LABEL);
            }
        }
        let cell = grid.row(ui, &tr::pb_mounting());
        let [mapping, rest] = rows::split(ui, cell);
        for (index, area) in rows::thirds(ui, mapping).into_iter().enumerate() {
            let axis = prefs.device.mounting[index];
            let direction = crate::posebridge::mounting::direction(index);
            let name = if axis == 0 {
                direction
            } else {
                format!("{direction} {}", axis_name(axis))
            };
            let trigger = rows::menu(ui, area, "mount", &name, editable)
                .on_hover_text(tr::pb_mounting_axes());
            if editable {
                egui::Popup::menu(&trigger).show(|ui| {
                    for axis in [-3, -2, -1, 1, 2, 3] {
                        ui.selectable_value(
                            &mut prefs.device.mounting[index],
                            axis,
                            axis_name(axis),
                        );
                    }
                });
            }
        }
        let [note, check] = rows::at(ui, rest, rows::Columns::new(ui.max_rect()).actions_mid);
        rows::text(ui, note, &tr::pb_mounting_right_handed(), theme::LABEL);
        if rows::action(ui, check, &tr::pb_mounting_check(), Style::Plain, true).clicked() {
            self.tab = Tab::Tracking;
        }
        let cell = grid.row(ui, &tr::pb_acquisition_section());
        let [modes, info] = rows::split(ui, cell);
        rows::choices(
            ui,
            modes,
            "posebridge-input",
            &mut prefs.device.input,
            &[
                (Input::Automatic, tr::pb_input_automatic()),
                (Input::RegisterQuaternion, tr::pb_input_registers()),
            ],
            editable,
        );
        rows::text(ui, info, &tr::pb_next_connection(), theme::LABEL);
        self.device_settings(ui, prefs, view, &mut grid);
        self.settings_actions(ui, prefs, service, view);
    }

    fn device_settings(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        view: &View,
        grid: &mut rows::Rows,
    ) {
        let current = Self::current_settings(prefs, view);
        let editable = self.baseline.is_some()
            && matches!(view.phase, Phase::Idle | Phase::Failed | Phase::Tracking)
            && view.magnetic.is_none();
        let cell = grid.row(ui, &tr::pb_sample_rate());
        let [rates, note] = rows::split(ui, cell);
        let rate = self.draft.rate;
        let trigger = rows::menu(ui, rates, "sensor-rate", &format!("{rate} Hz"), editable);
        if editable {
            egui::Popup::menu(&trigger).show(|ui| {
                for value in [1, 2, 5, 10, 20, 50, 100, 200] {
                    let label = choice(format!("{value} Hz"), value, rate, current.map(|s| s.rate));
                    ui.selectable_value(&mut self.draft.rate, value, label);
                }
            });
        }
        indicate_setting(ui, note, current.map(|s| s.rate == self.draft.rate));
        let cell = grid.row(ui, &tr::pb_output_format());
        let [formats, note] = rows::split(ui, cell);
        let format = self.draft.format;
        let trigger = rows::menu(
            ui,
            formats,
            "sensor-format",
            &format_label(format),
            editable,
        );
        if editable {
            egui::Popup::menu(&trigger).show(|ui| {
                for value in [0x61, 0x81, 0x84, 0xa4]
                    .into_iter()
                    .chain(pb::FULL_INERTIAL_20HZ_VALIDATED.then_some(0xe4))
                {
                    let label = choice(
                        format_label(value),
                        value,
                        format,
                        current.map(|s| s.format),
                    );
                    ui.selectable_value(&mut self.draft.format, value, label);
                }
            });
        }
        indicate_setting(ui, note, current.map(|s| s.format == self.draft.format));
        let cell = grid.row(ui, &tr::pb_fusion());
        let [modes, note] = rows::split(ui, cell);
        rows::choices(
            ui,
            modes,
            "sensor-fusion",
            &mut self.draft.six_axis,
            &[(false, tr::pb_nine_axis()), (true, tr::pb_six_axis())],
            editable,
        );
        rows::text(ui, note, &tr::pb_fusion_summary(), theme::LABEL)
            .on_hover_text(tr::pb_fusion_note());
        let cell = grid.row(ui, &tr::pb_enhanced_data());
        let [desc, action] = rows::at(ui, cell, rows::Columns::new(ui.max_rect()).actions_start);
        let profile = enhanced_profile((self.draft.rate == 20).then_some(7)) as u16;
        rows::text(
            ui,
            desc,
            &tr::pb_keeps_rate(format_label(profile)),
            theme::TEXT_SECONDARY,
        )
        .on_hover_text(tr::pb_prepare_note());
        if rows::action(
            ui,
            action,
            &tr::pb_prepare_enhanced(),
            Style::Plain,
            editable && (self.draft.format != profile || prefs.device.input != Input::Automatic),
        )
        .clicked()
        {
            self.draft.format = profile;
            self.prepare_stream = true;
            self.prepare_request = None;
        }
    }

    pub(super) fn settings_actions(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
    ) {
        let idle = !view.phase.busy() && view.magnetic.is_none();
        let valid = configuration(&prefs.device, false).is_ok();
        let count = self
            .baseline
            .map_or(0, |before| self.draft.differences(before))
            + usize::from(self.prepare_stream && prefs.device.input != Input::Automatic);
        let mut grid = rows::Rows::default();
        let line = grid.full(ui);
        let status = rows::label(ui, line, &tr::pb_pending(count));
        let [note, discard, apply] = rows::Columns::new(line).actions(ui, status);
        let [read, info] = rows::cut(ui, note, apply.width());
        if rows::action(
            ui,
            read,
            &tr::pb_read_settings(),
            Style::Plain,
            idle && valid,
        )
        .clicked()
        {
            self.send(service, Command::Inspect(prefs.device.clone()));
        }
        if rows::action(
            ui,
            discard,
            &tr::pb_discard_edits(),
            Style::Plain,
            count > 0 && idle,
        )
        .clicked()
        {
            if let Some(before) = self.baseline {
                self.draft = before;
            }
            self.prepare_stream = false;
            self.prepare_request = None;
        }
        if rows::action(
            ui,
            apply,
            &tr::pb_apply_changes(),
            Style::Primary,
            idle && valid && count > 0 && self.draft.validate().is_ok(),
        )
        .clicked()
        {
            self.send(
                service,
                Command::Apply(
                    prefs.device.clone(),
                    self.baseline.expect("enabled with observed settings"),
                    self.draft,
                ),
            );
            if self.error.is_none() && self.prepare_stream {
                self.prepare_request = Some(service.view().request);
            }
        }
        let hint = if self.baseline.is_none() {
            tr::pb_read_to_edit()
        } else if view.phase == Phase::Tracking {
            tr::pb_disconnect_to_apply()
        } else {
            tr::pb_apply_note()
        };
        rows::text(ui, info, &hint, theme::LABEL);
        if let Some(progress) = &view.apply {
            let row = grid.row(ui, &tr::pb_settings_action());
            if let Some(error) = &progress.error {
                rows::text(ui, row, error, theme::WARNING);
            } else {
                rows::text(
                    ui,
                    row,
                    &step_name(progress.step),
                    if progress.complete {
                        theme::SUCCESS
                    } else {
                        theme::LABEL
                    },
                );
            }
            if !progress.verified.is_empty() && !progress.complete {
                let verified: Vec<_> = progress
                    .verified
                    .iter()
                    .map(|step| step_name(step))
                    .collect();
                let row = grid.full(ui);
                rows::text(
                    ui,
                    row,
                    &tr::pb_readback_passed(verified.join(", ")),
                    theme::LABEL,
                );
            }
        } else if let Err(error) = self.draft.validate() {
            let row = grid.full(ui);
            rows::text(ui, row, &error, theme::WARNING);
        }
    }

    pub(super) fn maintenance(&mut self, ui: &mut egui::Ui, prefs: &Preferences, view: &View) {
        let editable = !view.phase.busy()
            && view.magnetic.is_none()
            && configuration(&prefs.device, false).is_ok();
        let mut grid = rows::Rows::default();
        for (label, note, commands, style) in [
            (
                tr::pb_calibration_reference(),
                tr::pb_calibration_note(),
                [
                    pb::DeviceCommand::ZeroYaw,
                    pb::DeviceCommand::AccelCalibrate,
                ],
                Style::Plain,
            ),
            (
                tr::pb_saved_settings(),
                tr::pb_saved_note(),
                [pb::DeviceCommand::Save, pb::DeviceCommand::ResetDefaults],
                Style::Danger,
            ),
        ] {
            let body = grid.row(ui, &label);
            let [buttons, detail] = rows::split(ui, body);
            let cells = rows::cut(ui, buttons, buttons.width() / 2.);
            for (cell, command) in cells.into_iter().zip(commands) {
                if rows::action(ui, cell, &command_label(&command), style, editable)
                    .on_hover_text(command_effect(&command))
                    .clicked()
                {
                    self.confirmation = Some((prefs.device.clone(), command));
                }
            }
            rows::text(ui, detail, &note, theme::LABEL);
        }
        let cell = grid.row(ui, &tr::pb_angle_reference());
        let [action, text] = rows::split(ui, cell);
        let command = pb::DeviceCommand::AngleReference;
        if rows::action(
            ui,
            action,
            &command_label(&command),
            Style::Danger,
            editable,
        )
        .clicked()
        {
            self.confirmation = Some((prefs.device.clone(), command.clone()));
        }
        rows::text(ui, text, &tr::pb_reference_warning(), theme::LABEL)
            .on_hover_text(command_effect(&command));
        let cell = grid.row(ui, &tr::pb_tab_magnetic());
        let [action, text] = rows::split(ui, cell);
        if rows::action(
            ui,
            action,
            &tr::pb_magnetic_calibration(),
            Style::Plain,
            true,
        )
        .clicked()
        {
            self.tab = Tab::Magnetic;
        }
        rows::text(ui, text, &tr::pb_magnetic_own_page(), theme::LABEL);
        operation_result(ui, view);
    }

    pub(super) fn confirm_operation(
        &mut self,
        context: &egui::Context,
        service: &Service,
        view: &View,
    ) {
        let Some((device, command)) = self.confirmation.clone() else {
            return;
        };
        let write = Command::Write(device.clone(), command.clone());
        // The service decides, not the phase: a start or save for the open
        // magnetic session goes into it while the phase reads busy.
        let refusal = view.refusal(&write);
        let response =
            egui::Modal::new(egui::Id::new("pose-device-confirmation")).show(context, |ui| {
                ui.set_max_width(420.);
                ui.strong(command_label(&command));
                ui.label(tr::pb_device(device.id.as_str()));
                ui.label(command_effect(&command));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(refusal.is_none(), egui::Button::new(tr::pb_confirm()))
                        .clicked()
                    {
                        self.send(service, write);
                        self.confirmation = None;
                    }
                    if ui.button(tr::pb_cancel()).clicked() {
                        self.confirmation = None;
                    }
                });
                if let Some(reason) = &refusal {
                    ui.small(reason);
                }
            });
        if response.should_close() {
            self.confirmation = None;
        }
    }
}

fn indicate_setting(ui: &mut egui::Ui, cell: egui::Rect, matches: Option<bool>) {
    let (text, tone) = match matches {
        Some(true) => (tr::pb_device_value(), crate::ui_kit::SUCCESS_TEXT),
        Some(false) => (tr::pb_pending_change(), theme::ACCENT_TEXT),
        None => (tr::pb_read_to_edit(), theme::LABEL),
    };
    rows::text(ui, cell, &text, tone);
}

/// An apply step in the interface language. `configuration` names the steps in
/// English, which stay its keys; one this build does not know shows as written.
fn step_name(step: &str) -> String {
    match step {
        "Reading current settings" => tr::pb_step_reading(),
        "Verifying all settings" => tr::pb_step_verifying(),
        "All settings verified" => tr::pb_step_verified(),
        "Sample rate" => tr::pb_setting_rate(),
        "Output format" => tr::pb_setting_format(),
        "Fusion mode" => tr::pb_setting_fusion(),
        other => other.to_owned(),
    }
}

fn choice<T: PartialEq + Copy>(
    text: impl Into<String>,
    value: T,
    selected: T,
    current: Option<T>,
) -> egui::RichText {
    let text = text.into();
    if current.as_ref() == Some(&value) {
        egui::RichText::new(format!("{text} ✓")).color(crate::theme::SUCCESS)
    } else if value == selected && current.is_some() {
        egui::RichText::new(format!("{text} •")).color(crate::theme::ACCENT)
    } else {
        egui::RichText::new(text)
    }
}
