use super::{
    Button, Cell, Command, Device, Panel, Phase, Preferences, Service, Setting, Settings, Tab,
    Transport, View, axis_name, command_effect, command_label, command_short, configuration, egui,
    enhanced_profile, form, format_label, operation_result, pb, theme,
};
use crate::app::dialog;
use crate::i18n::tr;
use crate::posebridge::Input;
use crate::ui_kit::menu;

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

    /// The sensor's state and the two things to do with the connection.
    pub(super) fn connection(
        &mut self,
        ui: &mut egui::Ui,
        cell: Cell,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
        enabled: bool,
    ) {
        let (note, tone) = self.connection_note(prefs, view);
        Setting::new(&tr::pb_sensor(), &note)
            .ink(tone)
            .before(ui, cell, cell.slot(1).left());
        let idle = !view.phase.busy() && view.magnetic.is_none();
        let id = ui.id().with("posebridge-connection");
        if let Some(device) = &view.magnetic {
            self.end_calibration(ui, cell.slot(1), id, device, service, view);
        } else if Button::new(&tr::pb_scan())
            .enabled(idle)
            .show(ui, cell.slot(1), id)
            .clicked()
        {
            self.send(service, Command::Scan(prefs.device.transport));
        }
        if view.phase.busy() {
            self.stop_button(ui, cell.slot(0), id, service, view);
        } else if Button::primary(&tr::pb_connect())
            .enabled(enabled && idle && configuration(&prefs.device, true).is_ok())
            .show(ui, cell.slot(0), id)
            .clicked()
        {
            prefs.remember();
            self.send(service, Command::Connect(prefs.device.clone()));
        }
    }

    pub(super) fn end_calibration(
        &mut self,
        ui: &mut egui::Ui,
        area: egui::Rect,
        id: egui::Id,
        device: &Device,
        service: &Service,
        view: &View,
    ) {
        let end = Command::Write(device.clone(), pb::DeviceCommand::MagStop);
        if Button::primary(&tr::pb_end_calibration())
            .enabled(view.admits(&end))
            .show(ui, area, id)
            .clicked()
        {
            self.send(service, end);
        }
    }

    pub(super) fn stop_button(
        &mut self,
        ui: &mut egui::Ui,
        area: egui::Rect,
        id: egui::Id,
        service: &Service,
        view: &View,
    ) {
        let label = match view.phase {
            Phase::Tracking => tr::pb_disconnect(),
            Phase::Magnetic => tr::pb_close_session(),
            _ => tr::pb_cancel_operation(),
        };
        if Button::new(&label)
            .enabled(view.phase != Phase::Stopping)
            .show(ui, area, id)
            .clicked()
        {
            self.send(service, Command::Stop);
        }
    }

    /// The found and the remembered sensors of the chosen transport.
    pub(super) fn device_choice(
        &mut self,
        ui: &mut egui::Ui,
        cell: Cell,
        prefs: &mut Preferences,
        view: &View,
    ) {
        let idle = !view.phase.busy() && view.magnetic.is_none();
        let transport = prefs.device.transport;
        let current = if prefs.device.id.is_empty() {
            tr::pb_choose_device()
        } else if prefs.device.name.is_empty() {
            prefs.device.id.clone()
        } else {
            prefs.device.name.clone()
        };
        let kind = match transport {
            Transport::Ble => tr::pb_bluetooth(),
            Transport::Usb => tr::pb_usb(),
        };
        Setting::new(&tr::pb_confirm_device(), &kind).dropdown(ui, cell, &current, idle, |ui| {
            let mut listed = false;
            for d in &view.devices {
                let kind = if d.transport == pb::TransportKind::Ble {
                    Transport::Ble
                } else {
                    Transport::Usb
                };
                if kind != transport {
                    continue;
                }
                listed = true;
                let label = format!("{} · {}", d.name, d.id);
                if menu::choice(ui, &label, prefs.device.id == d.id).clicked() {
                    prefs.select(kind, d.id.clone(), d.name.clone());
                }
            }
            for d in prefs
                .remembered
                .clone()
                .into_iter()
                .filter(|d| d.transport == transport)
            {
                listed = true;
                let label = tr::pb_remembered(d.id.as_str());
                if menu::choice(ui, &label, prefs.device.id == d.id).clicked() {
                    prefs.select(d.transport, d.id, d.name);
                }
            }
            if listed {
                menu::rule(ui);
            }
            if menu::item(ui, &tr::pb_tab_device()).clicked() {
                self.tab = Tab::Device;
            }
        });
    }

    pub(super) fn device(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
    ) {
        let editable = !view.phase.busy() && view.magnetic.is_none();
        let options = usize::from(has_link_option(prefs.device.transport));
        let mut cells = form::many(ui, 3 + options);
        let mut transport = prefs.device.transport;
        let changed = Setting::new(&tr::pb_connection(), &tr::pb_connection_note()).choice(
            ui,
            cells.next(),
            &mut transport,
            &[
                (Transport::Ble, tr::pb_bluetooth()),
                (Transport::Usb, tr::pb_usb()),
            ],
            editable,
        );
        if options > 0 {
            link_option(ui, cells.next(), prefs, editable);
        }
        let note = match prefs.device.input {
            Input::Automatic => tr::pb_input_automatic(),
            Input::RegisterQuaternion => tr::pb_input_registers(),
        };
        Setting::new(&tr::pb_acquisition_section(), &note)
            .hint(&tr::pb_next_connection())
            .choice(
                ui,
                cells.next(),
                &mut prefs.device.input,
                &[
                    (Input::Automatic, tr::pb_input_automatic_short()),
                    (Input::RegisterQuaternion, tr::pb_input_registers_short()),
                ],
                editable,
            );
        self.mounting(ui, cells.next(), prefs, editable);
        if changed {
            prefs.select(transport, String::new(), String::new());
            self.sync_settings(prefs, view);
        }
        form::end_group(ui);
        self.device_settings(ui, prefs, view);
        self.settings_actions(ui, prefs, service, view);
    }

    /// Which sensor axis points right, forward and up on the head.
    fn mounting(&mut self, ui: &mut egui::Ui, cell: Cell, prefs: &mut Preferences, editable: bool) {
        let check = tr::pb_mounting_check_link();
        let mut open = false;
        Setting::new(&tr::pb_mounting(), &tr::pb_mounting_right_handed())
            .hint(&tr::pb_mounting_axes())
            .link(&check, &mut open)
            .before(ui, cell, cell.control().left());
        if open {
            self.tab = Tab::Tracking;
        }
        let directions = [
            tr::pb_axis_right_short(),
            tr::pb_axis_forward_short(),
            tr::pb_axis_up_short(),
        ];
        for (index, (area, direction)) in cell.thirds().into_iter().zip(directions).enumerate() {
            let axis = prefs.device.mounting[index];
            let name = if axis == 0 {
                direction
            } else {
                format!("{direction} {}", axis_name(axis))
            };
            let current = &mut prefs.device.mounting[index];
            let id = ui.id().with(("mount", index));
            let (trigger, _) = form::dropdown_in(ui, area, id, &name, editable, |ui| {
                let options = [-3, -2, -1, 1, 2, 3].map(|axis| (axis, axis_name(axis)));
                menu::values(ui, current, options);
            });
            trigger.on_hover_text(tr::pb_mounting_axes());
        }
    }

    /// What is written to the sensor itself, once applied.
    fn device_settings(&mut self, ui: &mut egui::Ui, prefs: &Preferences, view: &View) {
        let current = Self::current_settings(prefs, view);
        let editable = self.baseline.is_some()
            && matches!(view.phase, Phase::Idle | Phase::Failed | Phase::Tracking)
            && view.magnetic.is_none();
        let [rate, format, fusion, enhanced] = form::cells(ui);
        let draft = &mut self.draft;
        let (note, ink) = indicate_setting(current.map(|s| s.rate == draft.rate));
        let label = format!("{} Hz", draft.rate);
        Setting::new(&tr::pb_sample_rate(), &note)
            .ink(ink)
            .dropdown(ui, rate, &label, editable, |ui| {
                let device = current.map(|s| s.rate);
                let options = [1, 2, 5, 10, 20, 50, 100, 200]
                    .map(|value| (value, marked(format!("{value} Hz"), device == Some(value))));
                menu::values(ui, &mut draft.rate, options);
            });
        let (note, ink) = indicate_setting(current.map(|s| s.format == draft.format));
        let label = format_label(draft.format);
        Setting::new(&tr::pb_output_format(), &note)
            .ink(ink)
            .dropdown(ui, format, &label, editable, |ui| {
                let device = current.map(|s| s.format);
                let options = [0x61, 0x81, 0x84, 0xa4]
                    .into_iter()
                    .chain(pb::FULL_INERTIAL_20HZ_VALIDATED.then_some(0xe4))
                    .map(|value| (value, marked(format_label(value), device == Some(value))));
                menu::values(ui, &mut draft.format, options);
            });
        Setting::new(&tr::pb_fusion(), &tr::pb_fusion_summary())
            .hint(&tr::pb_fusion_note())
            .choice(
                ui,
                fusion,
                &mut draft.six_axis,
                &[(false, tr::pb_nine_axis()), (true, tr::pb_six_axis())],
                editable,
            );
        let profile = enhanced_profile((draft.rate == 20).then_some(7)) as u16;
        let prepare = tr::pb_prepare_enhanced();
        let ready = editable && (draft.format != profile || prefs.device.input != Input::Automatic);
        let [prepare] = Setting::new(
            &tr::pb_enhanced_data(),
            &tr::pb_keeps_rate(format_label(profile)),
        )
        .hint(&tr::pb_prepare_note())
        .buttons(ui, enhanced, [Button::new(&prepare).enabled(ready)]);
        if prepare.clicked() {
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
        let hint = if self.baseline.is_none() {
            tr::pb_read_to_edit()
        } else if view.phase == Phase::Tracking {
            tr::pb_disconnect_to_apply()
        } else {
            tr::pb_apply_note()
        };
        let labels = [
            tr::pb_read_settings(),
            tr::pb_discard_edits(),
            tr::pb_apply_changes(),
        ];
        let row = form::row(ui);
        let [read, discard, apply] = Setting::new(&tr::pb_pending(count), &hint).buttons(
            ui,
            row,
            [
                Button::new(&labels[0]).enabled(idle && valid),
                Button::new(&labels[1]).enabled(count > 0 && idle),
                Button::primary(&labels[2])
                    .enabled(idle && valid && count > 0 && self.draft.validate().is_ok()),
            ],
        );
        if read.clicked() {
            self.send(service, Command::Inspect(prefs.device.clone()));
        }
        if discard.clicked() {
            if let Some(before) = self.baseline {
                self.draft = before;
            }
            self.prepare_stream = false;
            self.prepare_request = None;
        }
        if apply.clicked() {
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
        if let Some(progress) = &view.apply {
            let (step, ink) = match &progress.error {
                Some(error) => (error.clone(), theme::WARNING),
                None if progress.complete => (step_name(progress.step), theme::SUCCESS),
                None => (step_name(progress.step), theme::LABEL),
            };
            let passed = !progress.verified.is_empty() && !progress.complete;
            let mut cells = form::many(ui, 1 + usize::from(passed));
            Setting::new(&tr::pb_settings_action(), &step)
                .ink(ink)
                .plain(ui, cells.next());
            if passed {
                let verified: Vec<_> = progress
                    .verified
                    .iter()
                    .map(|step| step_name(step))
                    .collect();
                let verified = verified.join(", ");
                Setting::new(&tr::pb_readback_title(), &verified).plain(ui, cells.next());
            }
        } else if let Err(error) = self.draft.validate() {
            form::remark(ui, &error, theme::WARNING);
        }
    }

    pub(super) fn maintenance(&mut self, ui: &mut egui::Ui, prefs: &Preferences, view: &View) {
        use pb::DeviceCommand::{AccelCalibrate, AngleReference, ResetDefaults, Save, ZeroYaw};
        let editable = !view.phase.busy()
            && view.magnetic.is_none()
            && configuration(&prefs.device, false).is_ok();
        let [calibration, saved, reference, magnetic] = form::cells(ui);
        for (cell, name, note, commands, danger) in [
            (
                calibration,
                tr::pb_calibration_reference(),
                tr::pb_calibration_note(),
                vec![ZeroYaw, AccelCalibrate],
                false,
            ),
            (
                saved,
                tr::pb_saved_settings(),
                tr::pb_saved_note(),
                vec![Save, ResetDefaults],
                true,
            ),
            (
                reference,
                tr::pb_angle_reference(),
                tr::pb_reference_warning(),
                vec![AngleReference],
                true,
            ),
        ] {
            let left = u8::try_from(commands.len() - 1).expect("one or two commands");
            Setting::new(&name, &note).before(ui, cell, cell.slot(left).left());
            let id = ui.id().with(("maintenance", &name));
            for (slot, command) in (0..=left).rev().zip(commands) {
                let label = command_short(&command);
                let button = if danger {
                    Button::danger(&label)
                } else {
                    Button::new(&label)
                };
                if button
                    .enabled(editable)
                    .show(ui, cell.slot(slot), id)
                    .on_hover_text(format!(
                        "{}\n{}",
                        command_label(&command),
                        command_effect(&command)
                    ))
                    .clicked()
                {
                    self.confirmation = Some((prefs.device.clone(), command));
                }
            }
        }
        let open = tr::pb_magnetic_calibration();
        let [open] = Setting::new(&tr::pb_tab_magnetic(), &tr::pb_magnetic_own_page()).buttons(
            ui,
            magnetic,
            [Button::new(&open)],
        );
        if open.clicked() {
            self.tab = Tab::Magnetic;
        }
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
        let effect = command_effect(&command);
        let over = dialog::Over::Settings;
        let body = dialog::reading_cells(context, over, &effect);
        #[allow(clippy::cast_precision_loss, reason = "a few cells")]
        let rest = body as f32 * crate::ui_kit::NAV_CELL_HEIGHT - 39.;
        let cells = 2
            + body
            + refusal
                .as_deref()
                .map_or(0, |reason| dialog::text_cells(context, over, reason));
        let id = "pose-device-confirmation";
        let response = dialog::show(context, over, id, cells, |sheet| {
            sheet.title(&command_label(&command), None);
            sheet.reading(&tr::pb_confirm_device(), device.id.as_str(), 39.);
            sheet.reading(&tr::pb_confirm_effect(), &effect, rest);
            if let Some(reason) = &refusal {
                sheet.paragraph(reason, theme::WARNING);
            }
            let confirm = tr::pb_confirm();
            let tone = match command {
                pb::DeviceCommand::Save
                | pb::DeviceCommand::ResetDefaults
                | pb::DeviceCommand::AngleReference => dialog::Tone::Danger,
                _ => dialog::Tone::Primary,
            };
            sheet.actions(
                None,
                Some((&confirm, tone, refusal.is_none())),
                &tr::pb_cancel(),
            )
        });
        if response.inner == Some(dialog::Answer::Confirm) {
            self.send(service, write);
        }
        if response.inner.is_some() || response.should_close() {
            self.confirmation = None;
        }
    }
}

/// Whether a transport has a setting of its own here.
const fn has_link_option(transport: Transport) -> bool {
    match transport {
        Transport::Usb => true,
        Transport::Ble => cfg!(target_os = "windows"),
    }
}

/// The transport's own setting: the port's speed or, on Windows, the link's.
fn link_option(ui: &mut egui::Ui, cell: Cell, prefs: &mut Preferences, editable: bool) {
    match prefs.device.transport {
        Transport::Usb => {
            let control = cell.control();
            let hint = tr::pb_next_connection();
            Setting::new(&tr::pb_baud(), &tr::pb_baud_note())
                .hint(&hint)
                .before(ui, cell, control.left());
            let value = egui::DragValue::new(&mut prefs.device.baud).range(1..=921_600);
            form::number_in(ui, cell.slot(0), value, editable);
        }
        Transport::Ble => {
            Setting::new(&tr::pb_ble_throughput(), &tr::pb_ble_throughput_note())
                .hint(&tr::pb_next_connection())
                .enabled(editable)
                .switch(ui, cell, &mut prefs.device.throughput);
        }
    }
}

/// What a draft value is beside the one the device reported.
fn indicate_setting(matches: Option<bool>) -> (String, egui::Color32) {
    match matches {
        Some(true) => (tr::pb_device_value(), crate::ui_kit::SUCCESS_TEXT),
        Some(false) => (tr::pb_pending_change(), theme::ACCENT_TEXT),
        None => (tr::pb_read_to_edit(), theme::LABEL),
    }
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

/// The value the device reports, beside the one the draft has selected.
fn marked(name: String, on_device: bool) -> String {
    if on_device {
        format!("{name} ✓")
    } else {
        name
    }
}
