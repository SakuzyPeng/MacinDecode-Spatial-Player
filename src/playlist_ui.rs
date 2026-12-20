//! Playlist widgets emit commands; they never open media or write storage.
use crate::cover_textures::CoverTextures;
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
use eframe::egui::{self, RichText};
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
    open_position: Option<egui::Pos2>,
    name: String,
    editing: Option<PlaylistId>,
    deleting: Option<PlaylistId>,
}

/// The window's egui id, kept English so its remembered position survives a
/// language change; the title bar shows `tr::playlist_manage`.
const MANAGEMENT_TITLE: &str = "Manage playlists";

impl State {
    /// Open the management window to name a new list.
    pub fn new_playlist(&mut self, ui: &egui::Ui) {
        self.toggle_management(ManagementEntry::New, ui);
    }
    /// Open or close the management window.
    pub fn manage(&mut self, ui: &egui::Ui) {
        self.toggle_management(ManagementEntry::Manage, ui);
    }
    fn toggle_management(&mut self, entry: ManagementEntry, ui: &egui::Ui) {
        if self.opened_from == Some(entry) {
            self.opened_from = None;
            return;
        }
        if self.opened_from.is_none() {
            // Keep a dragged window's position unless it would cover its own launchers.
            let previous = ui
                .ctx()
                .memory(|m| m.area_rect(egui::Id::new(Some(MANAGEMENT_TITLE))));
            if previous.is_none_or(|rect| rect.intersects(ui.max_rect())) {
                self.open_position = Some(ui.clip_rect().right_top() + ui.spacing().item_spacing);
            }
        }
        self.opened_from = Some(entry);
        if entry == ManagementEntry::New {
            self.editing = None;
            self.name = tr::playlist_new();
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
                ui.label(tr::playlist_empty());
                ui.add(
                    egui::Label::new(RichText::new(tr::status_add_or_drop()).color(theme::MUTED))
                        .wrap(),
                );
                return;
            }
            // Ruled rows touch: the line between them is part of each row.
            ui.spacing_mut().item_spacing.y = 0.0;
            let columns = Columns::of(rect.x_range());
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
            let output = scroll.show_viewport(ui, |ui, viewport| {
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
                                        info,
                                        selected,
                                        playing,
                                        missing,
                                        error,
                                        hovered: response.hovered() || response.has_focus(),
                                    },
                                    covers,
                                );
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

pub fn actions(
    ui: &mut egui::Ui,
    summaries: &[PlaylistSummary],
    browse: &BrowseState,
) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.horizontal_centered(|ui| {
        if ui.button(tr::playlist_add_files()).clicked() {
            actions.push(Action::Add);
        }
        ui.add_enabled_ui(!browse.selected.is_empty(), |ui| {
            if ui.button(tr::playlist_remove()).clicked() {
                actions.push(Action::Remove);
            }
            ui.menu_button("⋯", |ui| {
                for (label, remove) in [
                    (tr::playlist_copy_to(), false),
                    (tr::playlist_move_to(), true),
                ] {
                    ui.menu_button(label, |ui| {
                        for p in summaries.iter().filter(|p| Some(p.id) != browse.playlist) {
                            if ui.button(p.display_name()).clicked() {
                                actions.push(Action::Transfer { to: p.id, remove });
                                ui.close();
                            }
                        }
                    });
                }
                for (label, up) in [
                    (tr::playlist_move_up(), true),
                    (tr::playlist_move_down(), false),
                ] {
                    if ui.button(label).clicked() {
                        actions.push(Action::MoveSelection(up));
                        ui.close();
                    }
                }
            });
        });
    });
    actions
}

#[allow(
    clippy::too_many_lines,
    reason = "one management window keeps list and confirmation actions together"
)]
pub fn management(
    context: &egui::Context,
    summaries: &[PlaylistSummary],
    v1_backup: Option<&Path>,
    state: &mut State,
) -> Vec<Action> {
    let mut actions = Vec::new();
    if state.opened_from.is_none() {
        return actions;
    }
    let mut open = true;
    let mut window = egui::Window::new(tr::playlist_manage());
    if let Some(position) = state.open_position.take() {
        window = window.current_pos(position);
    }
    window
        .id(egui::Id::new(Some(MANAGEMENT_TITLE)))
        .open(&mut open)
        .default_size([520.0, 600.0])
        .vscroll(true)
        .show(context, |ui| {
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| {
                    for (index, p) in summaries.iter().enumerate() {
                        ui.push_id(p.id.0, |ui| {
                            crate::ui_kit::card(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .selectable_label(
                                            state.editing == Some(p.id),
                                            egui::RichText::new(p.display_name()).strong(),
                                        )
                                        .clicked()
                                        && !p.now_playing
                                    {
                                        state.editing = Some(p.id);
                                        state.name.clone_from(&p.name);
                                    }
                                    crate::ui_kit::badge(
                                        ui,
                                        &p.count.to_string(),
                                        crate::ui_kit::BadgeTone::Neutral,
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let fixed = summaries
                                                .iter()
                                                .take_while(|p| p.now_playing)
                                                .count();
                                            let users = summaries.len() - fixed;
                                            let index = index.checked_sub(fixed);
                                            if index.is_some()
                                                && crate::ui_kit::danger_button(
                                                    ui,
                                                    &tr::playlist_delete(),
                                                )
                                                .clicked()
                                            {
                                                state.deleting = Some(p.id);
                                            }
                                            for (label, destination) in index
                                                .map(|index| {
                                                    [
                                                        (
                                                            "↓",
                                                            (index + 1 < users)
                                                                .then_some((index, index + 1)),
                                                        ),
                                                        (
                                                            "↑",
                                                            index
                                                                .checked_sub(1)
                                                                .map(|to| (index, to)),
                                                        ),
                                                    ]
                                                })
                                                .into_iter()
                                                .flatten()
                                            {
                                                if ui
                                                    .add_enabled(
                                                        destination.is_some(),
                                                        egui::Button::new(label),
                                                    )
                                                    .clicked()
                                                    && let Some((index, destination)) = destination
                                                {
                                                    let mut ids: Vec<_> = summaries[fixed..]
                                                        .iter()
                                                        .map(|p| p.id)
                                                        .collect();
                                                    ids.swap(index, destination);
                                                    actions.push(Action::Mutate(
                                                        Mutation::OrderPlaylists(ids),
                                                    ));
                                                }
                                            }
                                            let mut mode = p.mode;
                                            egui::ComboBox::from_id_salt("playlist-mode")
                                                .selected_text(crate::app::playback_mode_label(
                                                    mode, false,
                                                ))
                                                .show_ui(ui, |ui| {
                                                    for value in PlaybackMode::ALL {
                                                        ui.selectable_value(
                                                            &mut mode,
                                                            value,
                                                            crate::app::playback_mode_label(
                                                                value, false,
                                                            ),
                                                        );
                                                    }
                                                });
                                            if mode != p.mode {
                                                actions.push(Action::Mutate(Mutation::Mode(
                                                    p.id, mode,
                                                )));
                                            }
                                        },
                                    );
                                });
                                #[cfg(macinrender_output)]
                                if let Some(action) = state.measurements.draw(ui, p) {
                                    actions.push(action);
                                }
                                if state.deleting == Some(p.id) {
                                    ui.add_space(6.0);
                                    crate::ui_kit::banner(
                                        ui,
                                        crate::ui_kit::BannerTone::Warning,
                                        |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.colored_label(
                                                    crate::theme::WARNING,
                                                    tr::playlist_delete_confirm(),
                                                );
                                                if crate::ui_kit::danger_button(
                                                    ui,
                                                    &tr::playlist_delete_playlist(),
                                                )
                                                .clicked()
                                                {
                                                    actions.push(Action::Mutate(Mutation::Delete(
                                                        p.id,
                                                    )));
                                                    state.deleting = None;
                                                }
                                                if ui.button(tr::playlist_cancel()).clicked() {
                                                    state.deleting = None;
                                                }
                                            });
                                        },
                                    );
                                }
                            });
                            ui.add_space(4.0);
                        });
                    }
                });
            ui.add_space(6.0);
            crate::ui_kit::hairline(ui);
            ui.add_space(8.0);
            crate::ui_kit::section_title(ui, &tr::playlist_create_or_rename());
            ui.horizontal(|ui| {
                ui.text_edit_singleline(&mut state.name);
                let (submit_label, draft_label) = if state.editing.is_some() {
                    (tr::playlist_rename(), tr::playlist_new_short())
                } else {
                    (tr::playlist_create(), tr::playlist_reset_name())
                };
                if ui
                    .add_enabled(
                        !state.name.trim().is_empty(),
                        egui::Button::new(
                            egui::RichText::new(submit_label)
                                .strong()
                                .color(crate::theme::SURFACE),
                        )
                        .fill(crate::theme::ACCENT)
                        .stroke(egui::Stroke::new(1.0, crate::theme::ACCENT)),
                    )
                    .clicked()
                {
                    actions.push(Action::Mutate(state.editing.map_or_else(
                        || Mutation::Create(state.name.clone()),
                        |id| Mutation::Rename(id, state.name.clone()),
                    )));
                    state.name.clear();
                    state.editing = None;
                }
                if ui.button(draft_label).clicked() {
                    state.editing = None;
                    state.name = tr::playlist_new();
                }
            });
            if let Some(path) = v1_backup
                && let Some(name) = path.file_name()
            {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr::playlist_v1_backup(name.to_string_lossy().as_ref()))
                        .on_hover_text(path.display().to_string());
                    if ui.small_button(tr::playlist_open_folder()).clicked() {
                        actions.push(Action::OpenContainingFolder(path.to_owned()));
                    }
                });
            }
        });
    if !open {
        state.opened_from = None;
    }
    actions
}

/// Library folders, then any moved files that need the user's decision.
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
    fn of(x: egui::Rangef) -> Self {
        const NUMBER: f32 = 52.0;
        const ARTIST: f32 = 150.0;
        const ALBUM: f32 = 170.0;
        const VERSION: f32 = 120.0;
        const DURATION: f32 = 80.0;
        const STATUS: f32 = 140.0;
        const TITLE_MIN: f32 = 180.0;
        let fixed = NUMBER + VERSION + DURATION + STATUS;
        let room = x.span() - fixed;
        let (artist, album) = if room - ARTIST - ALBUM >= TITLE_MIN {
            (true, true)
        } else {
            (room - ARTIST >= TITLE_MIN, false)
        };
        let title_width =
            room - if artist { ARTIST } else { 0.0 } - if album { ALBUM } else { 0.0 };
        let mut left = x.min;
        let mut next = |width: f32| {
            let range = egui::Rangef::new(left, left + width.max(0.0));
            left += width.max(0.0);
            range
        };
        Self {
            number: next(NUMBER),
            title: next(title_width),
            artist: artist.then(|| next(ARTIST)),
            album: album.then(|| next(ALBUM)),
            version: next(VERSION),
            duration: next(DURATION),
            status: next(STATUS),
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
    label(columns.status, tr::playlist_column_status(), false);
}

fn paint_column_lines(ui: &egui::Ui, table: egui::Rect, columns: &Columns) {
    let painter = ui.painter_at(table);
    for x in columns.lines() {
        painter.vline(
            x + 0.5,
            table.y_range(),
            egui::Stroke::new(1.0, theme::RULE_SOFT),
        );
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
    if let Some(format) = &info.format {
        cell_text(
            ui,
            &painter,
            cell(columns.version, rect),
            &codec_label(format),
            egui::FontId::proportional(12.0),
            if format.joc || format.objects.is_some() {
                theme::ACCENT_TEXT
            } else {
                theme::TEXT_SECONDARY
            },
            false,
        );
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
