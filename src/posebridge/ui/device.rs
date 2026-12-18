use super::{
    Command, HeadSnapshot, Panel, Phase, Preferences, Service, Settings, Tab, Transport, View,
    axis_name, command_effect, command_label, configuration, egui, enhanced_profile, format_label,
    operation_result, pb, phase_tone, section, wide,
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
        prefs: &mut Preferences,
        head: &HeadSnapshot,
        service: &Service,
        view: &View,
        enabled: bool,
    ) -> bool {
        let mut recenter = false;
        ui.columns(2, |columns| {
            let name = if prefs.device.id.is_empty() {
                tr::pb_no_device_selected()
            } else if prefs.device.name.is_empty() {
                prefs.device.id.clone()
            } else {
                prefs.device.name.clone()
            };
            columns[0].add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
            columns[0].horizontal_wrapped(|ui| {
                ui.colored_label(phase_tone(view.phase), view.phase.label());
                if view.phase == Phase::Tracking
                    && let Some(s) = &view.snapshot
                {
                    ui.small(format!("{:.0} Hz", s.status.actual_rate_hz));
                }
            });
            columns[1].horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if view.phase == Phase::Tracking {
                        if ui.button(tr::pb_disconnect()).clicked() {
                            self.send(service, Command::Stop);
                        }
                    } else if view.phase.busy() {
                        // A session is closed rather than cancelled. Closing
                        // also ends a calibration it started, but only an End
                        // calibration clears the warning.
                        let label = if view.phase == Phase::Magnetic {
                            tr::pb_close_session()
                        } else {
                            tr::pb_cancel_operation()
                        };
                        if ui
                            .add_enabled(view.phase != Phase::Stopping, egui::Button::new(label))
                            .clicked()
                        {
                            self.send(service, Command::Stop);
                        }
                    } else if ui
                        .add_enabled(
                            enabled
                                && view.magnetic.is_none()
                                && configuration(&prefs.device, true).is_ok(),
                            egui::Button::new(tr::pb_connect()),
                        )
                        .clicked()
                    {
                        prefs.remember();
                        self.send(service, Command::Connect(prefs.device.clone()));
                    }
                    recenter = ui
                        .add_enabled(
                            head.status == crate::head_tracking::HeadStatus::BridgeActive,
                            egui::Button::new(tr::head_recenter()),
                        )
                        .clicked();
                });
            });
        });
        if let Some(device) = &view.magnetic {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::WARNING, tr::pb_magnetic_active());
                // Also inside an open magnetic session, where the service sends
                // the stop into the session instead of refusing it as busy.
                let end = Command::Write(device.clone(), pb::DeviceCommand::MagStop);
                if ui
                    .add_enabled(
                        view.admits(&end),
                        egui::Button::new(tr::pb_end_calibration()),
                    )
                    .clicked()
                {
                    self.send(service, end);
                }
            });
        } else if !enabled {
            ui.small(tr::pb_choose_output());
        } else if let Err(error) = configuration(&prefs.device, true) {
            ui.small(if prefs.device.id.is_empty() {
                tr::pb_choose_sensor_and_mounting()
            } else {
                error
                    .strip_prefix("invalid argument: ")
                    .unwrap_or(&error)
                    .to_owned()
            });
        }
        if let Some(error) = self.error.as_ref().or(view.error.as_ref()) {
            ui.add(
                egui::Label::new(egui::RichText::new(error).color(crate::theme::WARNING))
                    .truncate(),
            )
            .on_hover_text(error);
        }
        recenter
    }

    pub(super) fn device(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
    ) {
        if wide(ui) {
            ui.columns(2, |columns| {
                self.device_selection(&mut columns[0], prefs, service, view);
                self.device_settings(&mut columns[1], prefs, view);
            });
        } else {
            self.device_selection(ui, prefs, service, view);
            ui.add_space(12.);
            self.device_settings(ui, prefs, view);
        }
    }

    fn device_selection(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
    ) {
        self.source_selection(ui, prefs, service, view);
        self.sync_settings(prefs, view);
        Self::mounting_input(ui, prefs, !view.phase.busy() && view.magnetic.is_none());
    }

    fn source_selection(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        service: &Service,
        view: &View,
    ) {
        let editable = !view.phase.busy() && view.magnetic.is_none();
        section(ui, &tr::pb_sensor(), |ui| {
            ui.add_enabled_ui(editable, |ui| {
                let mut transport = prefs.device.transport;
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut transport, Transport::Ble, tr::pb_bluetooth());
                    ui.selectable_value(&mut transport, Transport::Usb, tr::pb_usb());
                    if ui.button(tr::pb_scan()).clicked() {
                        self.send(service, Command::Scan(transport));
                    }
                });
                if transport != prefs.device.transport {
                    prefs.select(transport, String::new(), String::new());
                }
                egui::ComboBox::from_id_salt("posebridge-device")
                    .width(ui.available_width())
                    .selected_text(if prefs.device.id.is_empty() {
                        tr::pb_choose_device()
                    } else if prefs.device.name.is_empty() {
                        prefs.device.id.clone()
                    } else {
                        prefs.device.name.clone()
                    })
                    .show_ui(ui, |ui| {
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
                                .selectable_label(
                                    prefs.device.id == d.id,
                                    tr::pb_remembered(d.id.as_str()),
                                )
                                .clicked()
                            {
                                prefs.select(d.transport, d.id, d.name);
                            }
                        }
                    });
                if transport == Transport::Usb {
                    ui.horizontal(|ui| {
                        ui.label(tr::pb_baud());
                        ui.add(egui::DragValue::new(&mut prefs.device.baud).range(1..=921_600));
                    });
                }
                #[cfg(target_os = "windows")]
                if transport == Transport::Ble {
                    ui.checkbox(&mut prefs.device.throughput, tr::pb_ble_throughput());
                }
            })
        });
    }

    fn mounting_input(ui: &mut egui::Ui, prefs: &mut Preferences, editable: bool) {
        ui.add_space(12.);
        section(ui, &tr::pb_mounting(), |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui.small(tr::pb_mounting_axes());
                ui.horizontal_wrapped(|ui| {
                    for index in 0..3 {
                        egui::ComboBox::from_id_salt(("mount", index))
                            .width(110.)
                            .selected_text(format!(
                                "{}: {}",
                                crate::posebridge::mounting::direction(index),
                                axis_name(prefs.device.mounting[index])
                            ))
                            .show_ui(ui, |ui| {
                                for axis in [-3, -2, -1, 1, 2, 3] {
                                    ui.selectable_value(
                                        &mut prefs.device.mounting[index],
                                        axis,
                                        axis_name(axis),
                                    );
                                }
                            });
                    }
                });
                ui.small(tr::pb_mounting_right_handed());
            })
        });
        ui.add_space(12.);
        section(ui, &tr::pb_acquisition_section(), |ui| {
            ui.add_enabled_ui(editable, |ui| {
                egui::ComboBox::from_id_salt("posebridge-input")
                    .width(ui.available_width())
                    .selected_text(if prefs.device.input == Input::Automatic {
                        tr::pb_input_automatic()
                    } else {
                        tr::pb_input_registers()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut prefs.device.input,
                            Input::Automatic,
                            tr::pb_input_automatic(),
                        );
                        ui.selectable_value(
                            &mut prefs.device.input,
                            Input::RegisterQuaternion,
                            tr::pb_input_registers(),
                        );
                    });
                ui.small(tr::pb_next_connection());
            })
        });
    }

    fn device_settings(&mut self, ui: &mut egui::Ui, prefs: &Preferences, view: &View) {
        let current = Self::current_settings(prefs, view);
        let editable = self.baseline.is_some()
            && matches!(view.phase, Phase::Idle | Phase::Failed | Phase::Tracking)
            && view.magnetic.is_none();
        section(ui, &tr::pb_stream(), |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr::pb_sample_rate());
                    egui::ComboBox::from_id_salt("sensor-rate")
                        .width(140.)
                        .selected_text(choice(
                            format!("{} Hz", self.draft.rate),
                            self.draft.rate,
                            self.draft.rate,
                            current.map(|s| s.rate),
                        ))
                        .show_ui(ui, |ui| {
                            for rate in [1, 2, 5, 10, 20, 50, 100, 200] {
                                let label = choice(
                                    format!("{rate} Hz"),
                                    rate,
                                    self.draft.rate,
                                    current.map(|s| s.rate),
                                );
                                ui.selectable_value(&mut self.draft.rate, rate, label);
                            }
                        });
                });
                ui.label(tr::pb_output_format());
                egui::ComboBox::from_id_salt("sensor-format")
                    .width(ui.available_width())
                    .selected_text(choice(
                        format_label(self.draft.format),
                        self.draft.format,
                        self.draft.format,
                        current.map(|s| s.format),
                    ))
                    .show_ui(ui, |ui| {
                        for format in [0x61, 0x81, 0x84, 0xa4]
                            .into_iter()
                            .chain(pb::FULL_INERTIAL_20HZ_VALIDATED.then_some(0xe4))
                        {
                            let label = choice(
                                format_label(format),
                                format,
                                self.draft.format,
                                current.map(|s| s.format),
                            );
                            ui.selectable_value(&mut self.draft.format, format, label);
                        }
                    });
            })
        });
        ui.add_space(12.);
        section(ui, &tr::pb_fusion(), |ui| {
            ui.add_enabled_ui(editable, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (mode, text) in [(false, tr::pb_nine_axis()), (true, tr::pb_six_axis())] {
                        let label =
                            choice(text, mode, self.draft.six_axis, current.map(|s| s.six_axis));
                        ui.selectable_value(&mut self.draft.six_axis, mode, label);
                    }
                });
                ui.small(tr::pb_fusion_note());
            })
        });
        ui.add_space(12.);
        section(ui, &tr::pb_enhanced_data(), |ui| {
            let profile = enhanced_profile((self.draft.rate == 20).then_some(7)) as u16;
            ui.small(tr::pb_keeps_rate(format_label(profile)));
            if ui
                .add_enabled(
                    editable
                        && (self.draft.format != profile || prefs.device.input != Input::Automatic),
                    egui::Button::new(tr::pb_prepare_enhanced()),
                )
                .clicked()
            {
                self.draft.format = profile;
                self.prepare_stream = true;
                self.prepare_request = None;
            }
            ui.small(tr::pb_prepare_note());
        });
    }

    pub(super) fn settings_actions(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        service: &Service,
        view: &View,
    ) {
        ui.separator();
        let idle = !view.phase.busy() && view.magnetic.is_none();
        let valid = configuration(&prefs.device, false).is_ok();
        let count = self
            .baseline
            .map_or(0, |before| self.draft.differences(before))
            + usize::from(self.prepare_stream && prefs.device.input != Input::Automatic);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(idle && valid, egui::Button::new(tr::pb_read_settings()))
                .clicked()
            {
                self.send(service, Command::Inspect(prefs.device.clone()));
            }
            if ui
                .add_enabled(count > 0 && idle, egui::Button::new(tr::pb_discard_edits()))
                .clicked()
            {
                if let Some(before) = self.baseline {
                    self.draft = before;
                }
                self.prepare_stream = false;
                self.prepare_request = None;
            }
            if ui
                .add_enabled(
                    idle && valid && count > 0 && self.draft.validate().is_ok(),
                    egui::Button::new(tr::pb_apply_changes()),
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
            ui.small(tr::pb_pending(count));
        });
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(crate::theme::SUCCESS, tr::pb_device_value());
            ui.colored_label(crate::theme::ACCENT, tr::pb_pending_change());
            ui.small(if self.baseline.is_none() {
                tr::pb_read_to_edit()
            } else if view.phase == Phase::Tracking {
                tr::pb_disconnect_to_apply()
            } else {
                tr::pb_apply_note()
            });
        });
        if let Some(progress) = &view.apply {
            if let Some(error) = &progress.error {
                ui.colored_label(crate::theme::WARNING, error);
            } else {
                ui.colored_label(
                    if progress.complete {
                        crate::theme::SUCCESS
                    } else {
                        crate::theme::MUTED
                    },
                    step_name(progress.step),
                );
            }
            if !progress.verified.is_empty() && !progress.complete {
                let verified: Vec<_> = progress
                    .verified
                    .iter()
                    .map(|step| step_name(step))
                    .collect();
                ui.small(tr::pb_readback_passed(verified.join(", ")));
            }
        } else if let Err(error) = self.draft.validate() {
            ui.colored_label(crate::theme::WARNING, error);
        }
    }

    pub(super) fn maintenance(&mut self, ui: &mut egui::Ui, prefs: &Preferences, view: &View) {
        let editable = !view.phase.busy()
            && view.magnetic.is_none()
            && configuration(&prefs.device, false).is_ok();
        if wide(ui) {
            ui.columns(2, |columns| {
                self.maintenance_group(&mut columns[0], prefs, editable, false);
                self.maintenance_group(&mut columns[1], prefs, editable, true);
            });
        } else {
            self.maintenance_group(ui, prefs, editable, false);
            ui.add_space(12.);
            self.maintenance_group(ui, prefs, editable, true);
        }
        operation_result(ui, view);
    }
    fn maintenance_group(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        editable: bool,
        persistent: bool,
    ) {
        section(
            ui,
            &if persistent {
                tr::pb_saved_settings()
            } else {
                tr::pb_calibration_reference()
            },
            |ui| {
                ui.small(if persistent {
                    tr::pb_saved_note()
                } else {
                    tr::pb_calibration_note()
                });
                let commands: &[pb::DeviceCommand] = if persistent {
                    &[
                        pb::DeviceCommand::Save,
                        pb::DeviceCommand::AngleReference,
                        pb::DeviceCommand::ResetDefaults,
                    ]
                } else {
                    &[
                        pb::DeviceCommand::ZeroYaw,
                        pb::DeviceCommand::AccelCalibrate,
                    ]
                };
                ui.add_enabled_ui(editable, |ui| {
                    for command in commands {
                        let label =
                            egui::RichText::new(command_label(command)).color(if persistent {
                                crate::theme::WARNING
                            } else {
                                crate::theme::TEXT
                            });
                        if ui.button(label).clicked() {
                            self.confirmation = Some((prefs.device.clone(), command.clone()));
                        }
                    }
                });
                if !persistent {
                    // A start from here would calibrate blind: only the
                    // session shows the field while it runs.
                    ui.add_space(4.);
                    if ui.button(tr::pb_magnetic_calibration()).clicked() {
                        self.tab = Tab::Magnetic;
                    }
                    ui.small(tr::pb_magnetic_own_page());
                }
            },
        );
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
