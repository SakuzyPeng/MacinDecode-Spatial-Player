//! File selection, playlist destinations and path-specific confirmations.
use super::{
    Catalog, EditDialog, MediaId, Mutation, PlayerApp, Request, Song, Tracks, clock, codec_label,
    egui, text, theme, tr,
};
use crate::library::{Destination, Removal, catalog::VersionFile};
use crate::playlist::{PlaylistId, PlaylistSummary};
use crate::playlist_ui::Action;
use egui::{FontId, Rect, RichText, ScrollArea};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Selection {
    pub ids: HashSet<MediaId>,
    reconcile: bool,
    stats: Option<Stats>,
    anchor: Option<MediaId>,
    view: String,
}

#[derive(Default)]
struct Stats {
    unavailable: usize,
    duration: u64,
    bytes: Option<u128>,
}

impl Selection {
    pub fn refresh(&mut self, catalog: &Catalog) {
        self.ids.retain(|&id| catalog.song_for(id).is_some());
        self.stats = None;
        self.reconcile = true;
    }

    pub fn all(&mut self, catalog: &Catalog, songs: &[usize]) {
        self.ids = songs.iter().map(|&s| catalog.songs[s].file.media).collect();
        self.stats = None;
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.anchor = None;
        self.stats = None;
    }

    pub fn prepare(&mut self, view: &str, catalog: &Catalog, songs: &[usize]) {
        if self.view != view {
            self.clear();
            view.clone_into(&mut self.view);
        }
        if std::mem::take(&mut self.reconcile) && !self.ids.is_empty() {
            self.ids = self
                .ordered(catalog, songs)
                .iter()
                .map(|s| s.file.media)
                .collect();
        }
    }

    pub fn select(
        &mut self,
        catalog: &Catalog,
        songs: &[usize],
        row: usize,
        modifiers: egui::Modifiers,
    ) {
        self.stats = None;
        let id = catalog.songs[songs[row]].file.media;
        let toggle = modifiers.command || modifiers.ctrl;
        if !toggle {
            self.ids.clear();
        }
        if modifiers.shift
            && let Some(anchor) = self.anchor
            && let Some(i) = songs
                .iter()
                .position(|&s| catalog.songs[s].file.media == anchor)
        {
            self.ids.extend(
                songs[i.min(row)..=i.max(row)]
                    .iter()
                    .map(|&s| catalog.songs[s].file.media),
            );
        } else {
            if !toggle || !self.ids.remove(&id) {
                self.ids.insert(id);
            }
            self.anchor = Some(id);
        }
    }

    pub fn ordered<'a>(&self, catalog: &'a Catalog, songs: &[usize]) -> Vec<&'a Song> {
        songs
            .iter()
            .map(|&i| &catalog.songs[i])
            .filter(|s| self.ids.contains(&s.file.media))
            .collect()
    }
}

pub(crate) enum Dialog {
    Remove {
        files: Vec<VersionFile>,
        mode: Removal,
        skipped: usize,
    },
    Create {
        name: String,
        media: Vec<MediaId>,
        move_from: Option<PlaylistId>,
    },
}

pub(crate) fn can_trash(song: &Song) -> bool {
    !song.file.unavailable && song.file.stamp.is_some()
}

impl Dialog {
    pub fn removal(songs: &[&Song], mode: Removal) -> Self {
        let files: Vec<_> = songs
            .iter()
            .filter(|s| mode == Removal::LibraryOnly || can_trash(s))
            .map(|s| s.file.clone())
            .collect();
        Self::Remove {
            skipped: songs.len() - files.len(),
            files,
            mode,
        }
    }
}

/// Shared by the album toolbar, library and playlist context menus.
pub(crate) fn destinations(
    ui: &mut egui::Ui,
    lists: &[PlaylistSummary],
    exclude: Option<PlaylistId>,
    move_items: bool,
    media: impl FnOnce() -> Vec<MediaId>,
) -> Option<Action> {
    let mut choice = None;
    ScrollArea::vertical().max_height(300.).show(ui, |ui| {
        for list in lists
            .iter()
            .filter(|l| !l.now_playing && Some(l.id) != exclude)
        {
            if ui.button(list.display_name()).clicked() {
                choice = Some(list.id);
            }
        }
    });
    ui.separator();
    let new = ui.button(tr::library_create_add()).clicked();
    if !new && choice.is_none() {
        return None;
    }
    ui.close();
    if let Some(to) = choice
        && exclude.is_some()
    {
        return Some(Action::Transfer {
            to,
            remove: move_items,
        });
    }
    let media = media();
    let move_from = if move_items { exclude } else { None };
    Some(match choice {
        Some(id) => Action::Mutate(Mutation::AddMedia {
            to: Destination::List(id),
            media,
            move_from,
        }),
        None => Action::FileDialog(Dialog::Create {
            name: String::new(),
            media,
            move_from,
        }),
    })
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    catalog: &Catalog,
    selected: &[&Song],
    lists: &[PlaylistSummary],
    requests: &mut Vec<Request>,
) {
    let Some(first) = selected.first() else {
        return;
    };
    if selected.len() > 1 {
        ui.label(tr::playlist_selected_count(selected.len()));
    }
    let play = if selected.len() == 1 {
        tr::playlist_play()
    } else {
        tr::library_play_selection()
    };
    if ui
        .add_enabled(
            selected.iter().any(|s| !s.file.unavailable),
            egui::Button::new(play),
        )
        .clicked()
    {
        requests.push(Request::Play(
            selected
                .iter()
                .filter(|s| !s.file.unavailable)
                .map(|s| s.file.media)
                .collect(),
            0,
        ));
        ui.close();
    }
    ui.menu_button(tr::library_add_to_playlist(), |ui| {
        if let Some(action) = destinations(ui, lists, None, false, || {
            selected.iter().map(|s| s.file.media).collect()
        }) {
            requests.push(Request::Playlist(action));
        }
    });
    ui.separator();
    if selected.len() == 1 {
        if ui.button(tr::playlist_open_folder()).clicked() {
            requests.push(Request::OpenFolder(first.file.path.clone()));
            ui.close();
        }
        if ui.button(tr::library_copy_path()).clicked() {
            ui.ctx()
                .copy_text(first.file.path.to_string_lossy().into_owned());
            ui.close();
        }
        if ui.button(tr::edit_info()).clicked()
            && let Some(i) = catalog.song_for(first.file.media)
        {
            requests.push(Request::Edit(EditDialog::song(catalog, i)));
            ui.close();
        }
    }
    let saved = selected.iter().all(|s| s.favourite);
    let label = if saved {
        tr::favourite_remove()
    } else {
        tr::favourite_add()
    };
    if ui
        .add_enabled(
            selected.iter().all(|s| s.identified()),
            egui::Button::new(label),
        )
        .on_disabled_hover_text(tr::favourite_unidentified())
        .clicked()
    {
        requests.push(Request::Mutate(Mutation::FavouriteSongs {
            content_ids: selected
                .iter()
                .filter_map(|s| s.content_id.clone())
                .collect(),
            on: !saved,
        }));
        ui.close();
    }
    ui.separator();
    for mode in [Removal::LibraryOnly, Removal::Trash] {
        let enabled = mode == Removal::LibraryOnly || selected.iter().any(|s| can_trash(s));
        if ui
            .add_enabled(enabled, egui::Button::new(removal_label(mode)))
            .clicked()
        {
            requests.push(Request::Playlist(Action::FileDialog(Dialog::removal(
                selected, mode,
            ))));
            ui.close();
        }
    }
}

pub(crate) fn removal_label(mode: Removal) -> RichText {
    match mode {
        Removal::LibraryOnly => RichText::new(tr::library_remove_file()),
        Removal::Trash => RichText::new(tr::library_trash_file()).color(theme::WARNING),
    }
}

fn size(bytes: u128) -> String {
    let hundredths = (bytes * 100 + 524_288) / 1_048_576;
    format!("{}.{:02} MiB", hundredths / 100, hundredths % 100)
}

fn bytes(file: &VersionFile) -> Option<u128> {
    file.stamp.as_ref().map(|s| u128::from(s.bytes()))
}

pub(super) fn info_bar(
    ui: &mut egui::Ui,
    area: Rect,
    tracks: Tracks,
    selected: &mut Selection,
    catalog: &Catalog,
) {
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0., theme::SIDE);
    super::hline(&painter, area.left(), area.right(), area.top(), theme::RULE);
    let [codec, rate, total] = tracks.tail(area);
    let left = area.with_max_x(codec.left());
    // Large multi-selections should cost nothing to sum on idle frames.
    let stats = selected.stats.get_or_insert_with(|| {
        let mut stats = Stats {
            bytes: Some(0),
            ..Stats::default()
        };
        for s in selected.ids.iter().filter_map(|&m| catalog.track(m)) {
            stats.unavailable += usize::from(s.file.unavailable);
            stats.duration = stats
                .duration
                .saturating_add(s.duration_ms().unwrap_or_default());
            stats.bytes = stats.bytes.zip(bytes(&s.file)).map(|(a, b)| a + b);
        }
        stats
    });
    let unavailable = stats.unavailable;
    let (message, badge, detail) = if selected.ids.len() == 1
        && let Some(s) = selected.ids.iter().next().and_then(|&m| catalog.track(m))
    {
        (
            s.file.path.display().to_string(),
            codec_label(&s.format),
            s.format
                .data_rate_kbps
                .map_or_else(|| "—".into(), |r| format!("{r} kb/s")),
        )
    } else {
        let hint = if unavailable > 0 {
            tr::library_unavailable_count(unavailable)
        } else {
            tr::library_selection_hint()
        };
        (
            hint,
            tr::playlist_selected_count(selected.ids.len()),
            clock(stats.duration),
        )
    };
    let total_size = stats.bytes.map_or_else(|| "—".into(), size);
    for (i, (rect, value)) in [
        (left, message),
        (codec, badge),
        (rate, detail),
        (total, total_size),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            super::vline(
                &painter,
                rect.left(),
                area.top(),
                area.bottom(),
                theme::RULE_SOFT,
            );
        }
        let ink = if i == 0 && unavailable > 0 {
            theme::WARNING
        } else {
            theme::TEXT_SECONDARY
        };
        text(
            &painter,
            rect.left_center() + egui::vec2(10., 0.),
            rect.width() - 20.,
            &value,
            FontId::proportional(11.),
            ink,
        );
        ui.interact(
            rect,
            ui.id().with(("selection-info", i)),
            egui::Sense::hover(),
        )
        .on_hover_text(value);
    }
}

impl PlayerApp {
    pub(super) fn file_dialog(&mut self, ctx: &egui::Context) {
        let bounds = ctx.content_rect().shrink(36.);
        if let Some((done, failed, failures)) = &self.library.removal_failures {
            let dialog = egui::Modal::new(egui::Id::new("file-errors")).show(ctx, |ui| {
                ui.set_width(bounds.width().min(600.));
                ui.colored_label(theme::WARNING, tr::library_removal_failed(*done, *failed));
                ScrollArea::vertical()
                    .max_height(bounds.height() * 0.6)
                    .show(ui, |ui| {
                        for error in failures {
                            ui.add(egui::Label::new(error).wrap());
                        }
                    });
                ui.button(tr::library_versions_close()).clicked()
            });
            if dialog.inner || dialog.should_close() {
                self.library.removal_failures = None;
            }
            return;
        }
        let Some(mut dialog) = self.shell.pages.dialog.take() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("file-operation"))
            .frame(
                egui::Frame::NONE
                    .fill(theme::SURFACE)
                    .stroke(egui::Stroke::new(1., theme::RULE))
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                let (label, enabled) = match &mut dialog {
                    Dialog::Create { name, media, .. } => {
                        ui.set_width(bounds.width().min(410.));
                        ui.heading(tr::library_create_add());
                        ui.label(tr::playlist_selected_count(media.len()));
                        let response = ui.add(
                            egui::TextEdit::singleline(name)
                                .desired_width(f32::INFINITY)
                                .hint_text(tr::playlist_name()),
                        );
                        if !response.has_focus() {
                            response.request_focus();
                        }
                        let valid = !name.trim().is_empty();
                        confirm = valid && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        (RichText::new(tr::playlist_create()), valid)
                    }
                    Dialog::Remove {
                        files,
                        mode,
                        skipped,
                    } => {
                        ui.set_width(bounds.width().min(640.));
                        ui.heading(removal_label(*mode));
                        ui.label(match mode {
                            Removal::LibraryOnly => tr::library_remove_confirm(files.len()),
                            Removal::Trash => tr::library_trash_confirm(files.len()),
                        });
                        if *skipped > 0 {
                            ui.colored_label(theme::WARNING, tr::library_skipped_files(*skipped));
                        }
                        ScrollArea::vertical()
                            .max_height((bounds.height() - 190.).clamp(80., 340.))
                            .show(ui, |ui| {
                                for file in files.iter() {
                                    ui.separator();
                                    let name =
                                        file.path.file_name().unwrap_or_default().to_string_lossy();
                                    let codec = self
                                        .library
                                        .catalog
                                        .track(file.media)
                                        .map_or_else(String::new, |s| codec_label(&s.format));
                                    ui.label(
                                        RichText::new(format!(
                                            "{codec}   {name}   {}",
                                            bytes(file).map_or_else(String::new, size)
                                        ))
                                        .strong(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(file.path.to_string_lossy())
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                }
                            });
                        (removal_label(*mode), !files.is_empty())
                    }
                };
                ui.separator();
                ui.horizontal(|ui| {
                    cancel = ui.button(tr::playlist_cancel()).clicked();
                    confirm |= ui.add_enabled(enabled, egui::Button::new(label)).clicked();
                });
            });
        if cancel || modal.should_close() {
            return;
        }
        if confirm {
            match dialog {
                Dialog::Create {
                    name,
                    media,
                    move_from,
                } => self.library.mutate(Mutation::AddMedia {
                    to: Destination::New(name),
                    media,
                    move_from,
                }),
                Dialog::Remove { files, mode, .. } => self.library.remove_files(files, mode),
            }
        } else {
            self.shell.pages.dialog = Some(dialog);
        }
    }
}
