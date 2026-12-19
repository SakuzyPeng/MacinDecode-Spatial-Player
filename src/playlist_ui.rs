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
    Switch(PlaylistId),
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

pub fn header(
    ui: &mut egui::Ui,
    summaries: &[PlaylistSummary],
    selected: Option<PlaylistId>,
    state: &mut State,
) -> Option<Action> {
    let mut action = None;
    ui.horizontal(|ui| {
        let title = summaries
            .iter()
            .find(|p| Some(p.id) == selected)
            .map_or_else(tr::playlist_loading, |p| {
                format!("{} · {}", p.display_name(), p.count)
            });
        let selector_width = (ui.available_width() - 100.0).max(80.0);
        ui.allocate_ui(
            egui::vec2(selector_width, ui.spacing().interact_size.y),
            |ui| {
                egui::ComboBox::from_id_salt("playlist-selector")
                    .width(selector_width)
                    .truncate()
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        for p in summaries {
                            if ui
                                .selectable_label(
                                    Some(p.id) == selected,
                                    format!("{} · {}", p.display_name(), p.count),
                                )
                                .clicked()
                            {
                                action = Some(Action::Switch(p.id));
                            }
                        }
                    });
            },
        );
        if ui.button("+").on_hover_text(tr::playlist_new()).clicked() {
            state.toggle_management(ManagementEntry::New, ui);
        }
        if ui
            .button("⋯")
            .on_hover_text(tr::playlist_manage())
            .clicked()
        {
            state.toggle_management(ManagementEntry::Manage, ui);
        }
    });
    action
}

#[allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "virtual rows use egui's bounded pixel scroll coordinates and keep row interaction together"
)]
pub fn contents(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    list: &PlaylistSnapshot,
    browse: &mut BrowseState,
    cursor: Option<&PlaybackCursor>,
    media_errors: &std::collections::HashMap<MediaId, Option<String>>,
    media_info: &std::collections::HashMap<MediaId, std::sync::Arc<MediaInfo>>,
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
            let stride = ROW_HEIGHT;
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt(("playlist-rows", list.summary.id.0))
                .max_height(rect.height())
                .auto_shrink([false, false]);
            if browse.restore_scroll {
                let index = browse
                    .saved
                    .scroll_entry
                    .and_then(|id| list.positions.get(&id))
                    .copied()
                    .unwrap_or(0);
                scroll = scroll.vertical_scroll_offset(
                    index as f32 * stride + browse.saved.scroll_offset.clamp(0.0, stride),
                );
                browse.restore_scroll = false;
            }
            let mut row_focused = false;
            let output = scroll.show_rows(ui, ROW_HEIGHT, list.entries.len(), |ui, range| {
                for index in range {
                    let entry = &list.entries[index];
                    let error = media_errors
                        .get(&entry.media)
                        .map_or(entry.error.as_ref(), Option::as_ref);
                    let playing = cursor.is_some_and(|c| {
                        c.attached && c.playlist == Some(list.summary.id) && c.entry.id == entry.id
                    });
                    let info = media_info
                        .get(&entry.media)
                        .or(entry.info.as_ref())
                        .map(std::sync::Arc::as_ref);
                    let response = ui
                        .push_id(entry.id.0, |ui| {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), ROW_HEIGHT),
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
                                    &Row {
                                        path: entry.source.path(),
                                        info,
                                        selected,
                                        playing,
                                        error: error.is_some(),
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
                    if response.double_clicked() {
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
            let top = (output.state.offset.y / stride).floor().max(0.0) as usize;
            browse.saved.scroll_entry = list.entries.get(top).map(|e| e.id);
            browse.saved.scroll_offset =
                (output.state.offset.y - top as f32 * stride).clamp(0.0, stride);
            if let Some(payload) = ui
                .interact(
                    rect,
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
    ui.horizontal(|ui| {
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
    folders: &Folders<'_>,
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
            folder_section(ui, folders, &mut actions);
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
fn folder_section(ui: &mut egui::Ui, folders: &Folders<'_>, actions: &mut Vec<Action>) {
    ui.separator();
    ui.label(RichText::new(tr::playlist_library_folders()).strong());
    ui.label(
        RichText::new(tr::playlist_library_folders_note())
            .size(11.5)
            .color(theme::LABEL),
    );
    if folders.roots.is_empty() {
        ui.label(RichText::new(tr::playlist_no_folders()).color(theme::MUTED));
    }
    for root in folders.roots {
        ui.push_id(("library-root", root.id.0), |ui| {
            ui.horizontal(|ui| {
                if ui.small_button(tr::playlist_remove_folder()).clicked() {
                    actions.push(Action::Mutate(Mutation::RemoveRoot(root.id)));
                }
                ui.add(egui::Label::new(root.path.display().to_string()).truncate());
            });
        });
    }
    ui.horizontal(|ui| {
        if ui.button(tr::playlist_add_folder()).clicked() {
            actions.push(Action::AddFolder);
        }
        if ui
            .add_enabled(
                !folders.roots.is_empty(),
                egui::Button::new(tr::playlist_scan_again()),
            )
            .clicked()
        {
            actions.push(Action::Rescan);
        }
    });
    if let Some(path) = folders.conflict
        && ui.button(tr::playlist_merge_folders()).clicked()
    {
        actions.push(Action::MergeFolders(path.to_owned()));
    }
    if folders.prompts.is_empty() {
        return;
    }
    ui.separator();
    ui.label(RichText::new(tr::playlist_moved_files()).strong());
    for prompt in folders.prompts {
        let (found, found_path) = &prompt.found;
        ui.push_id(("relink", found.0), |ui| {
            crate::ui_kit::card(ui, |ui| {
                ui.add(
                    egui::Label::new(tr::playlist_moved_found(
                        found_path.display().to_string().as_str(),
                    ))
                    .truncate(),
                );
                ui.label(
                    RichText::new(tr::playlist_moved_note())
                        .size(11.5)
                        .color(theme::LABEL),
                );
                for (missing, path) in &prompt.missing {
                    ui.horizontal(|ui| {
                        if ui.small_button(tr::playlist_moved_merge()).clicked() {
                            actions.push(Action::Mutate(Mutation::ResolveRelink {
                                prompt: Box::new(prompt.clone()),
                                from: Some(*missing),
                            }));
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.display().to_string()).color(theme::WARNING),
                            )
                            .truncate(),
                        );
                    });
                }
                if ui.small_button(tr::playlist_moved_dismiss()).clicked() {
                    actions.push(Action::Mutate(Mutation::ResolveRelink {
                        prompt: Box::new(prompt.clone()),
                        from: None,
                    }));
                }
            });
        });
    }
}

/// One ruled row: a square cover, the title over the artist and album, the
/// codec over the duration.
const ROW_HEIGHT: f32 = 40.0;
const COVER_SIDE: f32 = 30.0;
const RIGHT_COLUMN: f32 = 72.0;

#[allow(
    clippy::struct_excessive_bools,
    reason = "independent states of one row, each changing how it is painted"
)]
struct Row<'a> {
    path: &'a Path,
    info: Option<&'a MediaInfo>,
    selected: bool,
    playing: bool,
    error: bool,
    hovered: bool,
}

fn paint_row(ui: &egui::Ui, rect: egui::Rect, row: &Row<'_>, covers: &mut CoverTextures) {
    let painter = ui.painter_at(rect);
    let fill = if row.selected {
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
    if row.playing {
        painter.rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            egui::CornerRadius::ZERO,
            theme::ACCENT,
        );
    }

    let cover = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 6.0, rect.center().y - COVER_SIDE / 2.0),
        egui::vec2(COVER_SIDE, COVER_SIDE),
    );
    paint_cover(ui, &painter, cover, row.info, covers);

    let left = cover.right() + 9.0;
    let right = rect.right() - 6.0;
    let text_right = (right - RIGHT_COLUMN - 8.0).max(left);
    let empty = MediaInfo::default();
    let info = row.info.unwrap_or(&empty);
    let (title, title_from) = info.title(row.path);
    let title_color = if row.error {
        theme::WARNING
    } else if row.playing {
        theme::ACCENT_TEXT
    } else if title_from == Origin::Tag {
        theme::TEXT
    } else {
        theme::TEXT_SECONDARY
    };
    let line = |text: &str, size: f32, color, width: f32| {
        let mut job = egui::text::LayoutJob::single_section(
            text.to_owned(),
            egui::TextFormat::simple(egui::FontId::proportional(size), color),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let top = rect.top() + 5.0;
    let bottom = rect.top() + 22.0;
    painter.galley(
        egui::pos2(left, top),
        line(&title, 12.5, title_color, text_right - left),
        title_color,
    );
    // Artist, then album, as two cells split by a short rule rather than a
    // separator character.
    let mut x = left;
    if let Some(artist) = info.tags.performer() {
        let galley = line(artist, 11.0, theme::TEXT_SECONDARY, text_right - x);
        let width = galley.size().x;
        painter.galley(egui::pos2(x, bottom), galley, theme::TEXT_SECONDARY);
        x += width + 7.0;
    }
    if let Some((album, from)) = info.album(row.path)
        && x + 12.0 < text_right
    {
        if x > left {
            painter.vline(
                x - 4.0,
                egui::Rangef::new(bottom + 2.0, bottom + 11.0),
                egui::Stroke::new(1.0, theme::RULE),
            );
        }
        let color = if from == Origin::Tag {
            theme::LABEL
        } else {
            theme::MUTED
        };
        painter.galley(
            egui::pos2(x, bottom),
            line(&album, 11.0, color, text_right - x),
            color,
        );
    }

    if let Some(format) = &info.format {
        paint_badge(&painter, format, right, top, bottom, &line);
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

/// The codec over the duration, right-aligned. A badge declaring objects is
/// drawn in the accent colour.
fn paint_badge(
    painter: &egui::Painter,
    format: &Format,
    right: f32,
    top: f32,
    bottom: f32,
    line: &dyn Fn(&str, f32, egui::Color32, f32) -> std::sync::Arc<egui::Galley>,
) {
    let galley = line(
        &codec_label(format),
        10.0,
        theme::TEXT_SECONDARY,
        RIGHT_COLUMN,
    );
    let badge = egui::Rect::from_min_size(
        egui::pos2(right - galley.size().x - 10.0, top),
        galley.size() + egui::vec2(10.0, 4.0),
    );
    let (border, fill) = if format.joc || format.objects.is_some() {
        (theme::ACCENT, theme::ACCENT_SOFT)
    } else {
        (theme::RULE, egui::Color32::TRANSPARENT)
    };
    painter.rect(
        badge,
        egui::CornerRadius::ZERO,
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        badge.min + egui::vec2(5.0, 2.0),
        galley,
        theme::TEXT_SECONDARY,
    );
    if let Some(duration) = format.duration_ms {
        painter.text(
            egui::pos2(right, bottom),
            egui::Align2::RIGHT_TOP,
            clock(duration),
            egui::FontId::monospace(10.5),
            theme::LABEL,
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
