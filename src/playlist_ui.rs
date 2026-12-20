//! Playlist widgets emit commands; they never open media or write storage.
use crate::app::library_grid::Tracks;
use crate::cover_textures::CoverTextures;
mod manager;
use crate::i18n::tr;
use crate::library::Mutation;
use crate::library::{MediaInfo, Origin};
use crate::media::MediaCodec;
use crate::media::format::Format;
use crate::playlist::{
    BrowseState, EntryId, MediaId, PlaybackCursor, PlaybackMode, PlaylistId, PlaylistSnapshot,
    PlaylistSummary,
};
use crate::theme;
use crate::ui_kit::table;
use eframe::egui;
pub(crate) use manager::management;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[cfg(macinrender_output)]
mod measurements;
#[cfg(macinrender_output)]
pub(crate) use measurements::{Measurements, ScanStatus};

pub enum Action {
    #[cfg(macinrender_output)]
    Measure(PlaylistId, Vec<crate::app::ActiveEngine>),
    #[cfg(macinrender_output)]
    CancelMeasurement(PlaylistId),
    Add,
    Play(EntryId),
    Remove,
    Retry(EntryId),
    Relocate(MediaId),
    OpenContainingFolder(PathBuf),
    MoveSelection(bool),
    Drop {
        entries: HashSet<EntryId>,
        gap: usize,
    },
    Transfer {
        to: PlaylistId,
        remove: bool,
    },
    Mutate(Mutation),
    AddFolder,
    /// Confirm adding the folder that holds other library folders.
    MergeFolders(PathBuf),
    Rescan,
}

/// The library's folders and the moved files waiting for a decision, as the
/// management window shows them.
pub struct Folders<'a> {
    pub roots: &'a [crate::library::Root],
    pub counts: &'a std::collections::HashMap<crate::playlist::RootId, usize>,
    pub prompts: &'a [crate::library::RelinkPrompt],
    /// A folder whose adding was refused because it holds library folders.
    pub conflict: Option<&'a Path>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ManagementEntry {
    New,
    Manage,
}

#[derive(Default)]
pub struct State {
    #[cfg(macinrender_output)]
    pub(crate) measurements: Measurements,
    opened_from: Option<ManagementEntry>,
    name: String,
    editing: Option<PlaylistId>,
    deleting: Option<PlaylistId>,
}

impl State {
    pub fn managing(&self) -> bool {
        self.opened_from.is_some()
    }
    pub fn close_management(&mut self) {
        self.opened_from = None;
        self.deleting = None;
    }
    pub fn toggle_management(&mut self, new: bool) {
        let entry = if new {
            ManagementEntry::New
        } else {
            ManagementEntry::Manage
        };
        if self.opened_from == Some(entry) {
            self.close_management();
        } else {
            self.opened_from = Some(entry);
            self.deleting = None;
            if new {
                self.editing = None;
                self.name = tr::playlist_new();
            }
        }
    }
}

#[derive(Clone)]
struct DragEntries {
    playlist: PlaylistId,
    entries: HashSet<EntryId>,
}

#[allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "playlist rows share the same selection, drag and keyboard state"
)]
pub fn contents(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    tracks: Tracks,
    list: &PlaylistSnapshot,
    browse: &mut BrowseState,
    cursor: Option<&PlaybackCursor>,
    library: &crate::library::LibraryController,
    covers: &mut CoverTextures,
) -> Vec<Action> {
    let mut actions = Vec::new();
    // Buttons consume Enter during interaction. Capture it before drawing the
    // rows, and retain keyboard focus independently of pointer hover.
    let enter_pressed = ui.input(|input| input.key_pressed(egui::Key::Enter));
    let keyboard_allowed = !egui::Popup::is_any_open(ui.ctx());
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            if rect.height() < 1.0 {
                return;
            }
            if list.entries.is_empty() {
                let painter = ui.painter_at(rect);
                painter.text(
                    rect.center() - egui::vec2(0., 38.),
                    egui::Align2::CENTER_CENTER,
                    tr::playlist_empty(),
                    egui::FontId::proportional(15.),
                    theme::TEXT,
                );
                let hint = painter.layout(
                    tr::status_add_or_drop(),
                    egui::FontId::proportional(11.5),
                    theme::LABEL,
                    rect.width() - 32.,
                );
                painter.galley(
                    rect.center() - hint.size() * 0.5 - egui::vec2(0., 6.),
                    hint,
                    theme::LABEL,
                );
                let add = egui::Rect::from_center_size(
                    rect.center() + egui::vec2(0., 37.),
                    egui::vec2(170., 30.),
                );
                if ui
                    .put(add, egui::Button::new(tr::playlist_import_audio()))
                    .clicked()
                {
                    actions.push(Action::Add);
                }
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let columns = Columns::of(rect, tracks);
            paint_header(ui, rect, &columns);
            ui.allocate_exact_size(
                egui::vec2(rect.width(), table::HEADER),
                egui::Sense::hover(),
            );

            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("playlist-rows", list.summary.id.0))
                .max_height((rect.height() - table::HEADER).max(0.0))
                .auto_shrink([false, false]);
            if browse.restore_scroll {
                let index = browse
                    .saved
                    .scroll_entry
                    .and_then(|id| list.positions.get(&id))
                    .copied()
                    .unwrap_or(0);
                scroll = scroll.vertical_scroll_offset(
                    // A saved offset can refer to the old, taller rows.
                    table::top(index)
                        + browse
                            .saved
                            .scroll_offset
                            .clamp(0.0, table::height(index) - 1.0),
                );
                browse.restore_scroll = false;
            }
            let mut row_focused = false;
            let adjust = table::scroll_origin_adjustment(ui, rect.top() + table::HEADER);
            let output = scroll.show_viewport(ui, |ui, viewport| {
                ui.add_space(adjust);
                for index in table::visible(ui, viewport, list.entries.len()) {
                    let entry = &list.entries[index];
                    let missing = library.file_missing(entry);
                    let error = library
                        .media_errors
                        .get(&entry.media)
                        .map_or(entry.error.as_ref(), Option::as_ref);
                    let playing = cursor.is_some_and(|c| {
                        c.attached && c.playlist == Some(list.summary.id) && c.entry.id == entry.id
                    });
                    let info = library
                        .media_info
                        .get(&entry.media)
                        .or(entry.info.as_ref())
                        .map(std::sync::Arc::as_ref);
                    let editions =
                        library
                            .catalog
                            .version_for(entry.media)
                            .and_then(|(index, version)| {
                                let song = &library.catalog.songs[index];
                                (!missing && song.versions.len() > 1).then_some((song, version))
                            });
                    let response = ui
                        .push_id(entry.id.0, |ui| {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), table::height(index)),
                                egui::Sense::click_and_drag(),
                            );
                            let selected = browse.selected.contains(&entry.id);
                            response.widget_info(|| {
                                let title = info
                                    .and_then(|info| info.tags.title.as_deref())
                                    .unwrap_or_else(|| entry.source.display_name());
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    ui.is_enabled(),
                                    selected,
                                    format!("{:02}  {title}", index + 1),
                                )
                            });
                            if ui.is_rect_visible(rect) {
                                paint_row(
                                    ui,
                                    rect,
                                    &columns,
                                    &Row {
                                        number: index + 1,
                                        path: entry.source.path(),
                                        editions,
                                        info,
                                        selected,
                                        playing,
                                        missing,
                                        error,
                                        hovered: response.hovered() || response.has_focus(),
                                    },
                                    covers,
                                );
                                if let Some((song, version)) = editions {
                                    let trigger = ui
                                        .interact(
                                            cell(columns.version, rect),
                                            response.id.with("versions"),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    trigger.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::ComboBox,
                                            true,
                                            tr::library_versions(),
                                        )
                                    });
                                    egui::Popup::menu(&trigger).show(|ui| {
                                        ui.set_max_width(480.);
                                        ui.label(tr::playlist_version_hint());
                                        for choice in &song.versions {
                                            let current = choice.media == version.media;
                                            if ui
                                                .selectable_label(
                                                    current,
                                                    crate::app::version_choice(choice),
                                                )
                                                .clicked()
                                            {
                                                if current {
                                                    actions.push(Action::Play(entry.id));
                                                } else {
                                                    // Pick another file for this play only. Named lists
                                                    // retain their original file and order.
                                                    let mut media: Vec<_> = list
                                                        .entries
                                                        .iter()
                                                        .map(|e| e.media)
                                                        .collect();
                                                    media[index] = choice.media;
                                                    actions.push(Action::Mutate(
                                                        Mutation::PlayNow {
                                                            media,
                                                            start: index,
                                                        },
                                                    ));
                                                }
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            }
                            response
                        })
                        .inner
                        .on_hover_text(row_hover(entry.source.path(), info, error));
                    row_focused |= response.has_focus();
                    if response.clicked() {
                        response.request_focus();
                        if !enter_pressed {
                            let modifiers = ui.input(|i| i.modifiers);
                            browse.select(list, entry.id, modifiers.command, modifiers.shift);
                        }
                    }
                    // A second click on Locate must never start playback.
                    if missing
                        && response.clicked()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|p| columns.status.contains(p.x))
                    {
                        actions.push(Action::Relocate(entry.media));
                    } else if response.double_clicked() {
                        actions.push(Action::Play(entry.id));
                    }
                    if response.secondary_clicked() && !browse.selected.contains(&entry.id) {
                        browse.select(list, entry.id, false, false);
                    }
                    response.context_menu(|ui| {
                        if ui.button(tr::playlist_play()).clicked() {
                            actions.push(Action::Play(entry.id));
                            ui.close();
                        }
                        if ui.button(tr::playlist_retry_media()).clicked() {
                            actions.push(Action::Retry(entry.id));
                            ui.close();
                        }
                        if ui.button(tr::playlist_open_folder()).clicked() {
                            actions
                                .push(Action::OpenContainingFolder(entry.source.path().to_owned()));
                            ui.close();
                        }
                        if ui.button(tr::playlist_locate()).clicked() {
                            actions.push(Action::Relocate(entry.media));
                            ui.close();
                        }
                        ui.separator();
                        for (label, up) in [
                            (tr::playlist_move_up(), true),
                            (tr::playlist_move_down(), false),
                        ] {
                            if ui.button(label).clicked() {
                                actions.push(Action::MoveSelection(up));
                                ui.close();
                            }
                        }
                        if ui.button(tr::playlist_remove_selected()).clicked() {
                            actions.push(Action::Remove);
                            ui.close();
                        }
                    });
                    if response.drag_started() {
                        if !browse.selected.contains(&entry.id) {
                            browse.select(list, entry.id, false, false);
                        }
                        response.dnd_set_drag_payload(DragEntries {
                            playlist: list.summary.id,
                            entries: browse.selected.clone(),
                        });
                    }
                    if let Some(payload) = response.dnd_hover_payload::<DragEntries>()
                        && payload.playlist == list.summary.id
                    {
                        let below = ui
                            .input(|i| i.pointer.hover_pos())
                            .is_some_and(|p| p.y > response.rect.center().y);
                        let gap = index + usize::from(below);
                        let y = if below {
                            response.rect.bottom()
                        } else {
                            response.rect.top()
                        };
                        ui.painter().line_segment(
                            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                            egui::Stroke::new(2.0, theme::ACCENT),
                        );
                        if let Some(payload) = response.dnd_release_payload::<DragEntries>() {
                            actions.push(Action::Drop {
                                entries: payload.entries.clone(),
                                gap,
                            });
                        }
                    }
                }
            });
            paint_column_lines(ui, rect, &columns);
            let top = table::index_at(output.state.offset.y);
            browse.saved.scroll_entry = list.entries.get(top).map(|e| e.id);
            browse.saved.scroll_offset = (output.state.offset.y - table::top(top)).max(0.0);
            // Only the empty space after the last row appends. The header
            // and the scrollbar must never accept a drop.
            let body = output.inner_rect;
            let end = body.top() + output.content_size.y - output.state.offset.y;
            if end < body.bottom()
                && let Some(payload) = ui
                    .interact(
                        body.with_min_y(end.max(body.top())),
                        ui.id().with("playlist-drop-tail"),
                        egui::Sense::hover(),
                    )
                    .dnd_release_payload::<DragEntries>()
                && payload.playlist == list.summary.id
            {
                actions.push(Action::Drop {
                    entries: payload.entries.clone(),
                    gap: list.entries.len(),
                });
            }
            if keyboard_allowed
                && (row_focused
                    || (ui.rect_contains_pointer(rect) && !ui.ctx().egui_wants_keyboard_input()))
            {
                ui.input(|input| {
                    if input.modifiers.command && input.key_pressed(egui::Key::A) {
                        browse.selected = list.entries.iter().map(|e| e.id).collect();
                    }
                    if enter_pressed && let Some(id) = browse.saved.focus {
                        actions.push(Action::Play(id));
                    }
                    if input.key_pressed(egui::Key::Delete)
                        || input.key_pressed(egui::Key::Backspace)
                    {
                        actions.push(Action::Remove);
                    }
                });
            }
        },
    );
    actions
}

/// Folder management in Settings.
pub fn folder_section(ui: &mut egui::Ui, folders: &Folders<'_>, actions: &mut Vec<Action>) {
    use crate::app::settings_rows::{self as rows, Style};
    let mut grid = rows::Rows::default();
    let management = grid.row(ui, &tr::playlist_folder_actions());
    let columns = rows::Columns::new(ui.max_rect());
    let [buttons, count] = rows::at(ui, management, columns.control_end);
    let [add, scan] = rows::at(ui, buttons, columns.control_mid);
    if rows::action(ui, add, &tr::playlist_add_folder(), Style::Plain, true).clicked() {
        actions.push(Action::AddFolder);
    }
    if rows::action(
        ui,
        scan,
        &tr::playlist_scan_again(),
        Style::Plain,
        !folders.roots.is_empty(),
    )
    .clicked()
    {
        actions.push(Action::Rescan);
    }
    rows::text(
        ui,
        count,
        &tr::settings_nav_folders(folders.roots.len()),
        theme::LABEL,
    )
    .on_hover_text(tr::playlist_library_folders_note());
    if folders.roots.is_empty() {
        let empty = grid.full(ui);
        rows::text(ui, empty, &tr::playlist_no_folders(), theme::MUTED);
    }
    for root in folders.roots {
        let name = root
            .path
            .file_name()
            .unwrap_or_else(|| root.path.as_os_str())
            .to_string_lossy();
        let row = grid.row(ui, &name);
        let [path, count, remove] = columns.actions(ui, row);
        rows::text(ui, path, &root.path.display().to_string(), theme::TEXT);
        rows::text(
            ui,
            count,
            &tr::library_song_count(folders.counts.get(&root.id).copied().unwrap_or(0)),
            theme::LABEL,
        );
        ui.push_id(("library-root", root.id.0), |ui| {
            if rows::action(
                ui,
                remove,
                &tr::playlist_remove_folder(),
                Style::Danger,
                true,
            )
            .on_hover_text(root.path.display().to_string())
            .clicked()
            {
                actions.push(Action::Mutate(Mutation::RemoveRoot(root.id)));
            }
        });
    }
    if let Some(path) = folders.conflict {
        let row = grid.full(ui);
        let [note, merge] = rows::at(ui, row, columns.actions_start);
        rows::text(ui, note, &path.display().to_string(), theme::WARNING);
        if rows::action(
            ui,
            merge,
            &tr::playlist_merge_folders(),
            Style::Primary,
            true,
        )
        .clicked()
        {
            actions.push(Action::MergeFolders(path.to_owned()));
        }
    }
    draw_relink_rows(ui, &mut grid, folders.prompts, actions);
}

fn draw_relink_rows(
    ui: &mut egui::Ui,
    grid: &mut crate::app::settings_rows::Rows,
    prompts: &[crate::library::RelinkPrompt],
    actions: &mut Vec<Action>,
) {
    use crate::app::settings_rows::{self as rows, Style};
    for prompt in prompts {
        let (found, found_path) = &prompt.found;
        let header = grid.full(ui);
        ui.painter().rect_filled(
            header.with_max_y(header.bottom() - 1.),
            0.,
            crate::ui_kit::WARNING_SOFT,
        );
        let title = rows::label(ui, header, &tr::playlist_moved_files());
        rows::text(
            ui,
            title,
            &tr::playlist_moved_found(found_path.display().to_string()),
            theme::WARNING,
        );
        let note = grid.full(ui);
        rows::text(ui, note, &tr::playlist_moved_note(), theme::LABEL);
        for (missing, path) in &prompt.missing {
            let row = grid.full(ui);
            let [path_cell, merge] = rows::at(ui, row, rows::Columns::new(row).actions_start);
            rows::text(ui, path_cell, &path.display().to_string(), theme::TEXT);
            ui.push_id(("relink", found.0, missing.0), |ui| {
                if rows::action(ui, merge, &tr::playlist_moved_merge(), Style::Plain, true)
                    .clicked()
                {
                    actions.push(Action::Mutate(Mutation::ResolveRelink {
                        prompt: Box::new(prompt.clone()),
                        from: Some(*missing),
                    }));
                }
            });
        }
        let dismiss = grid.full(ui);
        if rows::action(
            ui,
            dismiss,
            &tr::playlist_moved_dismiss(),
            Style::Plain,
            true,
        )
        .clicked()
        {
            actions.push(Action::Mutate(Mutation::ResolveRelink {
                prompt: Box::new(prompt.clone()),
                from: None,
            }));
        }
    }
}

/// The playlist as a ruled table (design A's A5): number, title with its
/// cover, artist, album, version, duration and status, under a header row.
const COVER_SIDE: f32 = 28.0;

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent states of one row, each changing how it is painted"
)]
struct Row<'a> {
    number: usize,
    path: &'a Path,
    editions: Option<(
        &'a crate::library::catalog::Song,
        &'a crate::library::catalog::Version,
    )>,
    info: Option<&'a MediaInfo>,
    selected: bool,
    playing: bool,
    missing: bool,
    error: Option<&'a String>,
    hovered: bool,
}

/// Where each column is; artist and album give way in a narrow table.
struct Columns {
    number: egui::Rangef,
    title: egui::Rangef,
    artist: Option<egui::Rangef>,
    album: Option<egui::Rangef>,
    version: egui::Rangef,
    duration: egui::Rangef,
    status: egui::Rangef,
}

impl Columns {
    fn of(body: egui::Rect, tracks: Tracks) -> Self {
        let [version, status, duration] = tracks.tail(body);
        let artist = tracks
            .show_artist(body)
            .then(|| egui::Rangef::new(tracks.control_left, tracks.centre));
        let album = tracks
            .show_album(body)
            .then(|| egui::Rangef::new(tracks.centre, tracks.version));
        let number = egui::Rangef::new(body.left(), body.left() + 56.);
        let title = egui::Rangef::new(
            number.max,
            artist.or(album).map_or(tracks.version, |r| r.min),
        );
        Self {
            number,
            title,
            artist,
            album,
            version: version.x_range(),
            duration: duration.x_range(),
            status: status.x_range(),
        }
    }

    /// The left edges of every column but the first, for the column lines.
    fn lines(&self) -> Vec<f32> {
        [
            Some(self.title),
            self.artist,
            self.album,
            Some(self.version),
            Some(self.duration),
            Some(self.status),
        ]
        .into_iter()
        .flatten()
        .map(|range| range.min)
        .collect()
    }
}

fn cell(range: egui::Rangef, rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_x_y_ranges(range, rect.y_range())
}

/// Text cut to fit a cell, inset from its left edge or right-aligned.
fn cell_text(
    ui: &egui::Ui,
    painter: &egui::Painter,
    cell: egui::Rect,
    text: &str,
    font: egui::FontId,
    color: egui::Color32,
    right: bool,
) {
    let inset = 10.0;
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((cell.width() - 2.0 * inset).max(0.0));
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let x = if right {
        cell.right() - inset - galley.size().x
    } else {
        cell.left() + inset
    };
    painter.galley(
        egui::pos2(x, cell.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// The header row, and the column lines down to the bottom of the table
/// even below its last row.
fn paint_header(ui: &egui::Ui, table: egui::Rect, columns: &Columns) {
    let painter = ui.painter_at(table);
    let header = egui::Rect::from_min_size(table.min, egui::vec2(table.width(), table::HEADER));
    painter.rect_filled(header, egui::CornerRadius::ZERO, theme::SIDE);
    painter.hline(
        header.x_range(),
        header.bottom() - 0.5,
        egui::Stroke::new(1.0, theme::RULE_SOFT),
    );
    let font = egui::FontId::proportional(12.0);
    let label = |range: egui::Rangef, text: String, right: bool| {
        cell_text(
            ui,
            &painter,
            cell(range, header),
            &text,
            font.clone(),
            theme::LABEL,
            right,
        );
    };
    label(columns.number, "#".into(), true);
    label(columns.title, tr::library_column_title(), false);
    if let Some(range) = columns.artist {
        label(range, tr::library_column_artist(), false);
    }
    if let Some(range) = columns.album {
        label(range, tr::library_column_album(), false);
    }
    label(columns.version, tr::library_column_version(), false);
    label(columns.duration, tr::library_column_duration(), true);
    label(columns.status, tr::playlist_layout_status(), false);
}

fn paint_column_lines(ui: &egui::Ui, table: egui::Rect, columns: &Columns) {
    let painter = ui.painter_at(table);
    for x in columns.lines() {
        painter.vline(x, table.y_range(), egui::Stroke::new(1.0, theme::RULE_SOFT));
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one row's seven cells, painted left to right"
)]
fn paint_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    columns: &Columns,
    row: &Row<'_>,
    covers: &mut CoverTextures,
) {
    let painter = ui.painter_at(rect);
    let fill = if row.playing {
        theme::PRESSED
    } else if row.selected {
        theme::ACCENT_SOFT
    } else if row.hovered {
        theme::HOVER
    } else {
        egui::Color32::TRANSPARENT
    };
    painter.rect_filled(rect, egui::CornerRadius::ZERO, fill);
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, theme::RULE_SOFT),
    );
    // The number, or a level mark on the row that is playing.
    let number = cell(columns.number, rect);
    if row.playing {
        painter.rect_filled(rect.with_max_x(rect.left() + 3.), 0., theme::ACCENT);
        let base = egui::pos2(number.right() - 22.0, number.center().y + 6.0);
        for (i, height) in [6.0_f32, 11.0, 8.0].into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss, reason = "three bars")]
            let x = base.x + i as f32 * 4.0;
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(x, base.y - height),
                    egui::pos2(x + 2.5, base.y),
                ),
                egui::CornerRadius::ZERO,
                theme::ACCENT,
            );
        }
    } else {
        cell_text(
            ui,
            &painter,
            number,
            &row.number.to_string(),
            egui::FontId::monospace(11.0),
            theme::LABEL,
            true,
        );
    }
    let empty = MediaInfo::default();
    let info = row.info.unwrap_or(&empty);
    // The title, beside a small cover.
    let title_cell = cell(columns.title, rect);
    let cover = egui::Rect::from_min_size(
        egui::pos2(title_cell.left() + 8.0, rect.center().y - COVER_SIDE / 2.0),
        egui::vec2(COVER_SIDE, COVER_SIDE),
    );
    paint_cover(ui, &painter, cover, row.info, covers);
    let (title, title_from) = info.title(row.path);
    let title_color = if row.missing || row.error.is_some() {
        theme::WARNING
    } else if row.playing {
        theme::ACCENT_TEXT
    } else if title_from == Origin::Tag {
        theme::TEXT
    } else {
        theme::TEXT_SECONDARY
    };
    cell_text(
        ui,
        &painter,
        title_cell.with_min_x(cover.right()),
        &title,
        egui::FontId::proportional(12.5),
        title_color,
        false,
    );
    if let Some(range) = columns.artist
        && let Some(artist) = info.tags.performer()
    {
        cell_text(
            ui,
            &painter,
            cell(range, rect),
            artist,
            egui::FontId::proportional(12.0),
            theme::TEXT_SECONDARY,
            false,
        );
    }
    if let Some(range) = columns.album
        && let Some((album, from)) = info.album(row.path)
    {
        cell_text(
            ui,
            &painter,
            cell(range, rect),
            &album,
            egui::FontId::proportional(12.0),
            if from == Origin::Tag {
                theme::TEXT_SECONDARY
            } else {
                theme::MUTED
            },
            false,
        );
    }
    if let Some(format) = row
        .editions
        .map(|(_, v)| &v.format)
        .or(info.format.as_ref())
    {
        let badge = cell(columns.version, rect);
        if let Some((song, version)) = row.editions {
            cell_text(
                ui,
                &painter,
                badge.with_max_x(badge.right() - 12.),
                &crate::app::version_text(song, version),
                egui::FontId::proportional(12.),
                theme::ACCENT_TEXT,
                false,
            );
            crate::app::chevron(&painter, badge);
        } else {
            cell_text(
                ui,
                &painter,
                badge,
                &codec_label(format),
                egui::FontId::proportional(12.),
                theme::TEXT_SECONDARY,
                false,
            );
        }
        if let Some(duration) = format.duration_ms {
            cell_text(
                ui,
                &painter,
                cell(columns.duration, rect),
                &clock(duration),
                egui::FontId::monospace(11.0),
                theme::LABEL,
                true,
            );
        }
    }
    // What is wrong, and the way to fix it, where something is.
    let status = cell(columns.status, rect);
    if row.missing {
        cell_text(
            ui,
            &painter,
            status.with_max_y(rect.center().y + 2.0),
            &tr::playlist_file_not_found(),
            egui::FontId::proportional(11.0),
            theme::WARNING,
            false,
        );
        cell_text(
            ui,
            &painter,
            status.with_min_y(rect.center().y - 2.0),
            &tr::playlist_locate(),
            egui::FontId::proportional(11.0),
            theme::ACCENT_TEXT,
            false,
        );
    } else if let Some(error) = row.error {
        cell_text(
            ui,
            &painter,
            status,
            error.lines().next().unwrap_or_default(),
            egui::FontId::proportional(11.0),
            theme::WARNING,
            false,
        );
    } else if let Some(format) = &info.format {
        cell_text(
            ui,
            &painter,
            status,
            &crate::app::layout_text(format),
            egui::FontId::proportional(12.),
            theme::TEXT_SECONDARY,
            false,
        );
    }
}

fn paint_cover(
    ui: &egui::Ui,
    painter: &egui::Painter,
    cover: egui::Rect,
    info: Option<&MediaInfo>,
    covers: &mut CoverTextures,
) {
    let texture = info
        .and_then(|info| info.cover.as_deref())
        .and_then(|key| covers.get(ui.ctx(), key, crate::library::COVER_SIZES[0]));
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            cover,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        painter.rect(
            cover,
            egui::CornerRadius::ZERO,
            theme::STAGE,
            egui::Stroke::new(1.0, theme::RULE_SOFT),
            egui::StrokeKind::Inside,
        );
    }
}

/// What a row's badge says: the codec and the layout its container declares.
/// Codec names are not translated.
pub fn codec_label(format: &Format) -> String {
    match format.codec {
        MediaCodec::Ac4 => "AC-4".to_owned(),
        MediaCodec::Eac3 if format.joc => "E-AC-3 JOC".to_owned(),
        MediaCodec::Eac3 => format
            .layout
            .as_ref()
            .map_or_else(|| "E-AC-3".to_owned(), |layout| format!("E-AC-3 {layout}")),
        MediaCodec::Apac => match (&format.layout, format.ambisonic_order) {
            (Some(layout), _) => format!("APAC {layout}"),
            (None, Some(_)) => "APAC HOA".to_owned(),
            (None, None) => "APAC".to_owned(),
        },
    }
}

/// `m:ss`, or `h:mm:ss` past an hour.
pub fn clock(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The path, where an inferred title or album came from, the declared
/// objects, and any playback error.
fn row_hover(path: &Path, info: Option<&MediaInfo>, error: Option<&String>) -> String {
    let mut lines = vec![path.display().to_string()];
    if let Some(info) = info {
        if info.title(path).1 == Origin::FileName {
            lines.push(tr::playlist_title_from_file_name());
        }
        if info
            .album(path)
            .is_some_and(|(_, from)| from == Origin::Folder)
        {
            lines.push(tr::playlist_album_from_folder());
        }
        if let Some(objects) = info.format.as_ref().and_then(|f| f.objects) {
            lines.push(tr::playlist_objects(i64::from(objects)));
        }
    }
    if let Some(error) = error {
        lines.push(error.clone());
    }
    lines.join("\n")
}
