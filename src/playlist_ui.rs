//! Playlist widgets emit commands; they never open media or write storage.
use crate::i18n::tr;
use crate::library::Mutation;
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
                format!("{} · {}", p.name, p.count)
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
                                    format!("{} · {}", p.name, p.count),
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
            let stride = 34.0 + ui.spacing().item_spacing.y;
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
            let output = scroll.show_rows(ui, 34.0, list.entries.len(), |ui, range| {
                for index in range {
                    let entry = &list.entries[index];
                    let error = media_errors
                        .get(&entry.media)
                        .map_or(entry.error.as_ref(), Option::as_ref);
                    let playing = cursor.is_some_and(|c| {
                        c.attached && c.playlist == Some(list.summary.id) && c.entry.id == entry.id
                    });
                    let marker = if playing {
                        "▶ "
                    } else if error.is_some() {
                        "! "
                    } else {
                        ""
                    };
                    let response = ui
                        .push_id(entry.id.0, |ui| {
                            ui.add_sized(
                                [ui.available_width(), 34.0],
                                egui::Button::selectable(browse.selected.contains(&entry.id), ())
                                    .left_text(
                                        RichText::new(format!(
                                            "{marker}{:02}  {}",
                                            index + 1,
                                            entry.source.display_name()
                                        ))
                                        .size(12.0)
                                        .color(
                                            if error.is_some() {
                                                theme::WARNING
                                            } else {
                                                theme::TEXT
                                            },
                                        ),
                                    )
                                    .truncate()
                                    .sense(egui::Sense::click_and_drag()),
                            )
                        })
                        .inner
                        .on_hover_text(error.map_or_else(
                            || entry.source.path().display().to_string(),
                            |e| format!("{}\n{e}", entry.source.path().display()),
                        ));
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
                            if ui.button(&p.name).clicked() {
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
        .default_width(520.0)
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
                                            egui::RichText::new(&p.name).strong(),
                                        )
                                        .clicked()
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
                                            if crate::ui_kit::danger_button(
                                                ui,
                                                &tr::playlist_delete(),
                                            )
                                            .clicked()
                                            {
                                                state.deleting = Some(p.id);
                                            }
                                            for (label, destination) in [
                                                (
                                                    "↓",
                                                    (index + 1 < summaries.len())
                                                        .then_some(index + 1),
                                                ),
                                                ("↑", index.checked_sub(1)),
                                            ] {
                                                if ui
                                                    .add_enabled(
                                                        destination.is_some(),
                                                        egui::Button::new(label),
                                                    )
                                                    .clicked()
                                                    && let Some(destination) = destination
                                                {
                                                    let mut ids: Vec<_> =
                                                        summaries.iter().map(|p| p.id).collect();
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
