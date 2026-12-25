//! The manager replaces the right-hand playlist pane, retaining the current browse state.
use super::{
    Action, Mutation, Path, PlaybackMode, PlaylistSummary, State, Tracks, egui, theme, tr,
};
use crate::app::{
    playback_mode_label,
    settings_rows::{self as rows, Style},
};
use crate::ui_kit::menu;
use egui::{Rect, Ui, vec2};

fn columns(ui: &Ui, line: Rect, tracks: Tracks) -> [Rect; 4] {
    let [name, tail] = rows::at(ui, line, tracks.version);
    let [count, tail] = rows::at(ui, tail, tracks.layout);
    let [mode, actions] = rows::at(ui, tail, tracks.duration);
    [name, count, mode, actions]
}

pub(crate) fn management(
    root: &mut Ui,
    area: Rect,
    tracks: Tracks,
    summaries: &[PlaylistSummary],
    backup: Option<&Path>,
    state: &mut State,
) -> Vec<Action> {
    let mut actions = Vec::new();
    let ui = &mut rows::child(root, area);
    let top = rows::band(ui, crate::app::library_grid::HEADER_HEIGHT);
    let [title, done] = rows::at(ui, top, tracks.duration);
    ui.painter().text(
        egui::pos2(title.left() + 20., title.center().y),
        egui::Align2::LEFT_CENTER,
        tr::playlist_manage(),
        egui::FontId::proportional(16.),
        theme::TEXT,
    );
    if rows::action(ui, done, &tr::playlist_done(), Style::Primary, true).clicked()
        || (ui.input(|i| i.key_pressed(egui::Key::Escape))
            && !menu::has_keys(ui.ctx())
            && ui.memory(|m| m.top_modal_layer().is_none()))
    {
        state.close_management();
    }
    let mut grid = rows::Rows::default();
    let header = grid.full(ui);
    ui.painter()
        .rect_filled(header.with_max_y(header.bottom() - 1.), 0., theme::SIDE);
    for (cell, label) in columns(ui, header, tracks).into_iter().zip([
        tr::playlist_name(),
        tr::library_column_songs(),
        tr::playlist_mode(),
        tr::playlist_operations(),
    ]) {
        rows::text(ui, cell, &label, theme::LABEL);
    }
    let split = area.bottom() - crate::app::library_grid::FOOTER_HEIGHT;
    let mut lists = rows::child(ui, area.with_min_y(header.bottom()).with_max_y(split - 1.));
    let scroll = egui::ScrollArea::vertical()
        .id_salt("manage-playlists")
        .auto_shrink([false, false]);
    rows::scroll(&mut lists, scroll, |ui| {
        let fixed = summaries.iter().take_while(|p| p.now_playing).count();
        for (i, list) in summaries.iter().enumerate() {
            ui.push_id(list.id, |ui| {
                let line = grid.full(ui);
                manage_row(
                    ui,
                    columns(ui, line, tracks),
                    summaries,
                    i,
                    fixed,
                    state,
                    &mut actions,
                );
            });
        }
        if let Some(path) = backup
            && let Some(name) = path.file_name()
        {
            let line = grid.full(ui);
            let [desc, button] = rows::at(ui, line, tracks.layout);
            rows::text(
                ui,
                desc,
                &tr::playlist_v1_backup(name.to_string_lossy().as_ref()),
                theme::LABEL,
            )
            .on_hover_text(path.display().to_string());
            if rows::action(ui, button, &tr::playlist_open_folder(), Style::Plain, true).clicked() {
                actions.push(Action::OpenContainingFolder(path.to_owned()));
            }
        }
    });
    if let Some(action) = editor(ui, area.with_min_y(split), tracks, summaries, state) {
        actions.push(action);
    }
    actions
}

fn manage_row(
    ui: &mut Ui,
    [name, count, mode, ops]: [Rect; 4],
    summaries: &[PlaylistSummary],
    i: usize,
    fixed: usize,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    let list = &summaries[i];
    rows::text(ui, count, &tr::library_song_count(list.count), theme::LABEL);
    let current = playback_mode_label(list.mode, false);
    rows::dropdown(ui, mode, "manage-mode", &current, true, |ui| {
        for choice in PlaybackMode::ALL {
            let label = playback_mode_label(choice, false);
            if menu::choice(ui, &label, list.mode == choice).clicked() {
                actions.push(Action::Mutate(Mutation::Mode(list.id, choice)));
                ui.close();
            }
        }
    });
    let [rename, delete] = rows::cut(ui, ops, ops.width() / 2.);
    let edit = rows::action(
        ui,
        rename,
        &tr::playlist_rename(),
        Style::Plain,
        !list.now_playing,
    );
    if rows::action(
        ui,
        delete,
        &tr::playlist_delete(),
        Style::Danger,
        !list.now_playing,
    )
    .clicked()
    {
        state.deleting = Some(list.id);
    }
    #[cfg(macinrender_output)]
    let name = if state.measurements.active.is_some() {
        let [short, measure] = rows::tail(ui, name, 116.);
        if let Some(action) = state.measurements.draw(ui, list, measure) {
            actions.push(action);
        }
        short
    } else {
        name
    };
    let name = if list.now_playing {
        name
    } else {
        let [label, arrows] = rows::tail(ui, name, 52.);
        let buttons = rows::cut(ui, arrows, 26.);
        for (cell, (label, delta)) in buttons.into_iter().zip([("↑", -1), ("↓", 1)]) {
            let target = i
                .checked_add_signed(delta)
                .filter(|&j| (fixed..summaries.len()).contains(&j));
            if rows::action(ui, cell, label, Style::Plain, target.is_some()).clicked()
                && let Some(j) = target
            {
                let mut ids: Vec<_> = summaries[fixed..].iter().map(|p| p.id).collect();
                ids.swap(i - fixed, j - fixed);
                actions.push(Action::Mutate(Mutation::OrderPlaylists(ids)));
            }
        }
        label
    };
    let label = rows::action(
        ui,
        name,
        &list.display_name(),
        Style::Choice(state.editing == Some(list.id)),
        !list.now_playing,
    );
    if edit.clicked() || label.clicked() {
        state.deleting = None;
        state.editing = Some(list.id);
        state.name.clone_from(&list.name);
    }
}

fn editor(
    ui: &mut Ui,
    footer: Rect,
    tracks: Tracks,
    summaries: &[PlaylistSummary],
    state: &mut State,
) -> Option<Action> {
    let [input, tail] = rows::at(ui, footer, tracks.layout);
    let [submit, reset] = rows::at(ui, tail, tracks.duration);
    let exists = |id| summaries.iter().any(|p| p.id == id && !p.now_playing);
    if let Some(id) = state.deleting.filter(|&id| exists(id)) {
        let name = &summaries.iter().find(|p| p.id == id)?.name;
        rows::text(
            ui,
            input,
            &format!("{}  {name}", tr::playlist_delete_confirm()),
            theme::WARNING,
        );
        if rows::action(
            ui,
            submit,
            &tr::playlist_delete_playlist(),
            Style::Danger,
            true,
        )
        .clicked()
        {
            state.deleting = None;
            if state.editing == Some(id) {
                state.editing = None;
                state.name.clear();
            }
            return Some(Action::Mutate(Mutation::Delete(id)));
        }
        if rows::action(ui, reset, &tr::playlist_cancel(), Style::Plain, true).clicked() {
            state.deleting = None;
        }
        return None;
    }
    state.deleting = None;
    if state.editing.is_some_and(|id| !exists(id)) {
        state.editing = None;
        state.name.clear();
    }
    let [caption, field] = rows::cut(ui, input, 128.);
    let (title, save, clear) = if state.editing.is_some() {
        (
            tr::playlist_rename(),
            tr::playlist_rename(),
            tr::playlist_new_short(),
        )
    } else {
        (
            tr::playlist_new(),
            tr::playlist_create(),
            tr::playlist_reset_name(),
        )
    };
    rows::text(ui, caption, &title, theme::LABEL);
    let mut inner = rows::child(ui, field);
    let response = inner.put(
        field.shrink2(vec2(8., 6.)),
        egui::TextEdit::singleline(&mut state.name)
            .id_salt("playlist-editor")
            .vertical_align(egui::Align::Center),
    );
    let enabled = !state.name.trim().is_empty();
    if rows::action(ui, submit, &save, Style::Primary, enabled).clicked()
        || enabled && response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
    {
        let name = std::mem::take(&mut state.name);
        return Some(Action::Mutate(match state.editing.take() {
            None => Mutation::Create(name),
            Some(id) => Mutation::Rename(id, name),
        }));
    }
    if rows::action(ui, reset, &clear, Style::Plain, true).clicked() {
        state.editing = None;
        state.name = tr::playlist_new();
    }
    None
}
