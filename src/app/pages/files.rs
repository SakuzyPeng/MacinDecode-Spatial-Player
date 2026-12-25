//! File selection, playlist destinations and path-specific confirmations.
use super::{
    Catalog, EditDialog, MediaId, Mutation, Page, PlayerApp, Request, Song, Tracks, clock,
    codec_label, egui, text, theme, tr,
};
use crate::app::dialog::{self, Answer, End, File, Over, Tone};
use crate::library::{Destination, Removal, catalog::VersionFile};
use crate::playlist::{PlaylistId, PlaylistSummary};
use crate::playlist_ui::Action;
use crate::ui_kit::menu;
use egui::{FontId, Rect};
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

/// Play next, and add to the queue: the first of what can be done with songs
/// besides playing them.
pub(crate) fn queue_items(ui: &mut egui::Ui, media: Vec<MediaId>) -> Option<Action> {
    let mut chosen = None;
    for (label, next) in [(tr::queue_play_next(), true), (tr::queue_add(), false)] {
        if menu::item_enabled(ui, &label, !media.is_empty()).clicked() {
            chosen = Some(next);
            ui.close();
        }
    }
    chosen.map(|next| Action::Queue { media, next })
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
    let mut lists = lists
        .iter()
        .filter(|l| !l.now_playing && Some(l.id) != exclude)
        .peekable();
    if lists.peek().is_some() {
        menu::scroll(ui, 10. * menu::ROW, |ui| {
            for list in lists {
                if menu::item(ui, &list.display_name()).clicked() {
                    choice = Some(list.id);
                }
            }
        });
        menu::rule(ui);
    }
    let new = menu::item(ui, &tr::library_create_add()).clicked();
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
        menu::heading(ui, &tr::playlist_selected_count(selected.len()));
    }
    let play = if selected.len() == 1 {
        tr::playlist_play()
    } else {
        tr::library_play_selection()
    };
    let playable: Vec<_> = selected
        .iter()
        .filter(|s| !s.file.unavailable)
        .map(|s| s.file.media)
        .collect();
    if menu::item_enabled(ui, &play, !playable.is_empty()).clicked() {
        requests.push(Request::Play(playable.clone(), 0));
        ui.close();
    }
    requests.extend(queue_items(ui, playable).map(Request::Playlist));
    menu::sub(ui, &tr::library_add_to_playlist(), |ui| {
        if let Some(action) = destinations(ui, lists, None, false, || {
            selected.iter().map(|s| s.file.media).collect()
        }) {
            requests.push(Request::Playlist(action));
        }
    });
    menu::rule(ui);
    if selected.len() == 1 {
        if menu::item(ui, &tr::playlist_open_folder()).clicked() {
            requests.push(Request::OpenFolder(first.file.path.clone()));
            ui.close();
        }
        if menu::item(ui, &tr::library_copy_path()).clicked() {
            ui.ctx()
                .copy_text(first.file.path.to_string_lossy().into_owned());
            ui.close();
        }
        if menu::item(ui, &tr::edit_info()).clicked()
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
    let identified = selected.iter().all(|s| s.identified());
    if menu::item_enabled(ui, &label, identified)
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
    menu::rule(ui);
    for mode in [Removal::LibraryOnly, Removal::Trash] {
        let response = if mode == Removal::LibraryOnly {
            menu::item(ui, &removal_text(mode))
        } else {
            menu::danger(
                ui,
                &removal_text(mode),
                selected.iter().any(|s| can_trash(s)),
            )
        };
        if response.clicked() {
            requests.push(Request::Playlist(Action::FileDialog(Dialog::removal(
                selected, mode,
            ))));
            ui.close();
        }
    }
}

pub(crate) fn removal_text(mode: Removal) -> String {
    match mode {
        Removal::LibraryOnly => tr::library_remove_file(),
        Removal::Trash => tr::library_trash_file(),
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
    /// A file as the tables name it: the song's title over the whole path.
    fn dialog_file(&self, file: &VersionFile, end: impl FnOnce(&str) -> End) -> File {
        let song = self.library.catalog.track(file.media);
        File {
            title: song.map_or_else(
                || {
                    file.path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                },
                |song| song.title.clone(),
            ),
            path: file.path.to_string_lossy().into_owned(),
            end: end(&song.map_or_else(String::new, |s| codec_label(&s.format))),
        }
    }

    pub(in crate::app) fn file_dialog(&mut self, ctx: &egui::Context) {
        let over = if self.shell.page == Page::Stage {
            Over::Stage
        } else {
            Over::Library
        };
        if let Some((done, failed, failures)) = &self.library.removal_failures {
            let files: Vec<_> = failures
                .iter()
                .map(|failure| match &failure.file {
                    Some(file) => self.dialog_file(file, |_| End::Reason(failure.error.clone())),
                    None => File {
                        title: tr::library_removal_title(),
                        path: String::new(),
                        end: End::Reason(failure.error.clone()),
                    },
                })
                .collect();
            let rows = dialog::list_cells(ctx, over, &files, 2);
            let shown = dialog::show(ctx, over, "file-errors", rows + 2, |sheet| {
                let counts = tr::library_removal_failed(*done, *failed);
                sheet.title(
                    &tr::library_removal_title(),
                    Some((&counts, theme::WARNING)),
                );
                sheet.files(sheet.left() - super::CELL, &files);
                sheet.actions(None, None, &tr::library_versions_close())
            });
            if shown.inner.is_some() || shown.should_close() {
                self.library.removal_failures = None;
            }
            return;
        }
        let Some(mut open) = self.shell.pages.dialog.take() else {
            return;
        };
        let mut entered = false;
        let modal = match &mut open {
            Dialog::Create { name, media, .. } => {
                dialog::show(ctx, over, "file-operation", 3, |sheet| {
                    let count = tr::playlist_selected_count(media.len());
                    sheet.title(&tr::playlist_new(), Some((&count, theme::LABEL)));
                    let response = sheet.input(&tr::playlist_name(), super::CELL, name);
                    if !response.has_focus() {
                        response.request_focus();
                    }
                    let valid = !name.trim().is_empty();
                    entered = valid && sheet.ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let create = tr::playlist_create();
                    sheet.actions(
                        None,
                        Some((&create, Tone::Primary, valid)),
                        &tr::playlist_cancel(),
                    )
                })
            }
            Dialog::Remove {
                files,
                mode,
                skipped,
            } => {
                let listed: Vec<_> = files
                    .iter()
                    .map(|file| {
                        let size = bytes(file).map_or_else(|| "—".to_owned(), size);
                        self.dialog_file(file, |codec| End::Facts(codec.to_owned(), size))
                    })
                    .collect();
                let rows = dialog::list_cells(ctx, over, &listed, 3);
                dialog::show(ctx, over, "file-operation", rows + 3, |sheet| {
                    let label = removal_text(*mode);
                    let (question, ink) = match mode {
                        Removal::LibraryOnly => (
                            tr::library_remove_confirm(files.len()),
                            theme::TEXT_SECONDARY,
                        ),
                        Removal::Trash => (tr::library_trash_confirm(files.len()), theme::WARNING),
                    };
                    let left_out = tr::library_skipped_files(*skipped);
                    let aside = (*skipped > 0).then_some((left_out.as_str(), theme::WARNING));
                    sheet.title(&label, aside);
                    sheet.note(&question, ink);
                    sheet.files(sheet.left() - super::CELL, &listed);
                    // The title names the library; the button need not again.
                    let (confirm, tone) = match mode {
                        Removal::LibraryOnly => (tr::playlist_remove(), Tone::Primary),
                        Removal::Trash => (label.clone(), Tone::Danger),
                    };
                    let confirm = (confirm.as_str(), tone, !files.is_empty());
                    sheet.actions(None, Some(confirm), &tr::playlist_cancel())
                })
            }
        };
        if modal.inner == Some(Answer::Cancel) || modal.should_close() {
            return;
        }
        if entered || modal.inner == Some(Answer::Confirm) {
            match open {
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
            self.shell.pages.dialog = Some(open);
        }
    }
}
