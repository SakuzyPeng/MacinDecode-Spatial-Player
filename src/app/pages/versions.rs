//! The version picker is also the file manager. A playlist may point at
//! a folded copy, so every action uses a file's own ID and path.
use super::{Catalog, MediaId, Mutation, PlayerApp, State, egui, theme, tr, version_choice};
use crate::library::{Removal, catalog::VersionFile};
use egui::{RichText, ScrollArea};

pub(super) struct Dialog {
    current: MediaId,
    confirm: Option<(VersionFile, Removal)>,
}

impl State {
    pub(in crate::app) fn manage_versions(&mut self, current: MediaId) {
        self.versions = Some(Dialog {
            current,
            confirm: None,
        });
    }
}

impl Dialog {
    /// Background scans can reorder the catalog while a dialog is open.
    pub(super) fn valid(&self, catalog: &Catalog) -> bool {
        let Some((index, _)) = catalog.version_for(self.current) else {
            return false;
        };
        self.confirm.as_ref().is_none_or(|(target, _)| {
            catalog.songs[index]
                .versions
                .iter()
                .flat_map(super::Version::files)
                .any(|file| file == target)
        })
    }
}

fn removal_label(mode: Removal) -> String {
    match mode {
        Removal::LibraryOnly => tr::library_remove_file(),
        Removal::Trash => tr::library_trash_file(),
    }
}

fn file_details(ui: &mut egui::Ui, file: &VersionFile) {
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(name.as_ref()).strong().color(theme::TEXT));
        if let Some(stamp) = &file.stamp {
            let hundredths = (u128::from(stamp.bytes()) * 100 + 524_288) / 1_048_576;
            ui.colored_label(
                theme::LABEL,
                format!("{}.{:02} MiB", hundredths / 100, hundredths % 100),
            );
        }
        if file.unavailable {
            ui.colored_label(theme::WARNING, tr::library_file_unavailable());
        }
    });
    ui.add(
        egui::Label::new(RichText::new(file.path.to_string_lossy()).color(theme::TEXT_SECONDARY))
            .wrap()
            .selectable(true),
    );
}

impl PlayerApp {
    /// Returns the original row and the chosen file only for a play request.
    pub(super) fn show_versions(
        &mut self,
        ctx: &egui::Context,
        playlist: bool,
    ) -> Option<(MediaId, MediaId)> {
        let mut dialog = self.shell.pages.versions.take()?;
        let current = dialog.current;
        let catalog = &self.library.catalog;
        let (index, _) = catalog.version_for(current)?;
        let song = &catalog.songs[index];
        let playing = self.playing_media();
        let mut play = None;
        let mut reveal = None;
        let mut remove = None;
        let mut close = false;
        let mut cancel = false;
        let bounds = ctx.content_rect().shrink(32.);
        let modal = egui::Modal::new(egui::Id::new((
            "version-files",
            current,
            dialog.confirm.is_some(),
        )))
        .frame(
            egui::Frame::NONE
                .fill(theme::SURFACE)
                .stroke(egui::Stroke::new(1., theme::RULE))
                .inner_margin(14),
        )
        .show(ctx, |ui| {
            ui.set_width(bounds.width().min(680.));
            ui.set_max_height(bounds.height());
            ui.spacing_mut().item_spacing.y = 6.;
            if let Some((target, mode)) = &dialog.confirm {
                ui.heading(removal_label(*mode));
                ui.separator();
                ScrollArea::vertical()
                    .id_salt("confirm")
                    .max_height(bounds.height() * 0.6)
                    .show(ui, |ui| {
                        file_details(ui, target);
                        ui.label(match mode {
                            Removal::LibraryOnly => tr::library_remove_confirm(),
                            Removal::Trash => tr::library_trash_confirm(),
                        });
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    cancel = ui.button(tr::playlist_cancel()).clicked();
                    if ui
                        .button(RichText::new(removal_label(*mode)).color(theme::WARNING))
                        .clicked()
                    {
                        remove = Some(Mutation::RemoveFile(target.clone(), *mode));
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.heading(tr::library_manage_versions());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button(tr::library_versions_close()).clicked();
                });
            });
            if playlist {
                ui.colored_label(theme::LABEL, tr::playlist_version_hint());
            }
            ScrollArea::vertical()
                .id_salt("versions")
                .max_height((bounds.height() - 96.).max(80.))
                .show(ui, |ui| {
                    for version in &song.versions {
                        let choice = version_choice(version);
                        for file in version.files() {
                            ui.push_id(file.media, |ui| {
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    if Some(file.media) == playing {
                                        ui.colored_label(
                                            theme::ACCENT_TEXT,
                                            tr::library_version_playing(),
                                        );
                                    } else if file.media == current {
                                        ui.colored_label(
                                            theme::ACCENT_TEXT,
                                            tr::library_version_current(),
                                        );
                                    }
                                    if file.media != version.file.media {
                                        ui.colored_label(theme::LABEL, tr::library_version_copy());
                                    }
                                    if ui
                                        .add_enabled(
                                            !file.unavailable,
                                            egui::Button::new(&choice)
                                                .wrap()
                                                .selected(file.media == current),
                                        )
                                        .clicked()
                                    {
                                        play = Some((current, file.media));
                                    }
                                });
                                file_details(ui, file);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            !file.unavailable,
                                            egui::Button::new(tr::playlist_play()),
                                        )
                                        .clicked()
                                    {
                                        play = Some((current, file.media));
                                    }
                                    if ui.button(tr::playlist_open_folder()).clicked() {
                                        reveal = Some(file.path.clone());
                                    }
                                    if ui.button(tr::library_copy_path()).clicked() {
                                        ctx.copy_text(file.path.to_string_lossy().into_owned());
                                    }
                                    for mode in [Removal::LibraryOnly, Removal::Trash] {
                                        let enabled = mode == Removal::LibraryOnly
                                            || (!file.unavailable && file.stamp.is_some());
                                        if ui
                                            .add_enabled(
                                                enabled,
                                                egui::Button::new(removal_label(mode)),
                                            )
                                            .clicked()
                                        {
                                            dialog.confirm = Some((file.clone(), mode));
                                        }
                                    }
                                });
                            });
                        }
                    }
                });
        });
        if let Some(path) = reveal {
            self.library.open_containing_folder(path);
        }
        if let Some(mutation) = remove {
            self.library.mutate(mutation);
        } else if play.is_none() && !close {
            if (cancel || modal.should_close()) && dialog.confirm.take().is_none() {
                return None;
            }
            self.shell.pages.versions = Some(dialog);
        }
        play
    }
}
