//! Settings → Shortcuts: every action with its keys. A press on a key waits
//! for another one, which takes its place.
use super::settings_form::{self as form, Button, Cell, KeyBox, Setting};
use super::settings_window::SettingsSection;
use super::{PlayerApp, shell, theme};
use crate::i18n::tr;
use crate::shortcuts::{self, Action, Chord, Refusal, Shortcuts};
use eframe::egui::{self, Color32, Event, Id, Key, Ui, pos2};
use std::collections::HashSet;

/// The key that is being changed.
struct Waiting {
    action: Action,
    slot: usize,
    /// What was pressed and could not be taken, and why.
    refused: Option<(Chord, Refusal)>,
    /// Its box, which holds the keyboard meanwhile.
    id: Id,
    /// Chosen by keyboard, which then stays where it is on the page.
    by_key: bool,
}

#[derive(Default)]
pub(super) struct KeyChange {
    waiting: Option<Waiting>,
    /// Keys that are still down and have done what they were pressed for. A
    /// press belongs to the recorder, or to the jump to a page, through its
    /// release: what the key repeats and types meanwhile goes nowhere.
    captured: HashSet<Key>,
}

pub(super) enum KeyUse {
    Keep,
    Consume,
    Capture,
}

impl KeyChange {
    fn at(&self, action: Action) -> Option<&Waiting> {
        self.waiting
            .as_ref()
            .filter(|waiting| waiting.action == action)
    }

    fn stop(&mut self, ctx: &egui::Context) {
        if let Some(waiting) = self.waiting.take() {
            ctx.memory_mut(|memory| {
                if waiting.by_key {
                    memory.set_focus_lock_filter(waiting.id, egui::EventFilter::default());
                } else {
                    memory.surrender_focus(waiting.id);
                }
            });
        }
    }

    /// Filter in event order. A single pass can contain a press, its text,
    /// its release and another press of the same key.
    pub(super) fn filter(&mut self, ctx: &egui::Context, mut handle: impl FnMut(&Event) -> KeyUse) {
        let mut spent = false;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                let typed = std::mem::take(&mut spent);
                match event {
                    Event::Key {
                        key,
                        physical_key,
                        pressed: down,
                        ..
                    } => {
                        let place = physical_key.unwrap_or(*key);
                        if !down {
                            return !self.captured.remove(&place) && self.waiting.is_none();
                        }
                        if self.captured.contains(&place) {
                            spent = true;
                            return false;
                        }
                        match handle(event) {
                            KeyUse::Keep => true,
                            KeyUse::Consume => false,
                            KeyUse::Capture => {
                                self.captured.insert(place);
                                spent = true;
                                false
                            }
                        }
                    }
                    Event::Text(_) if typed => false,
                    _ => matches!(handle(event), KeyUse::Keep),
                }
            });
        });
    }

    fn record(&mut self, ctx: &egui::Context, keys: &mut Shortcuts) {
        let mut pressed = Vec::new();
        self.filter(ctx, |event| {
            pressed.push(match event {
                Event::Key {
                    key,
                    physical_key,
                    repeat,
                    modifiers,
                    ..
                } => {
                    if *repeat {
                        return KeyUse::Capture;
                    }
                    (*key, *physical_key, *modifiers)
                }
                // The clipboard's keys arrive as what they do.
                Event::Copy => (Key::C, None, egui::Modifiers::COMMAND),
                Event::Cut => (Key::X, None, egui::Modifiers::COMMAND),
                Event::Paste(_) => (Key::V, None, egui::Modifiers::COMMAND),
                Event::Text(_) => return KeyUse::Consume,
                _ => return KeyUse::Keep,
            });
            KeyUse::Capture
        });
        for (key, physical, held) in pressed {
            let Some(waiting) = &mut self.waiting else {
                break;
            };
            let (action, slot) = (waiting.action, waiting.slot);
            match key {
                Key::Escape => self.stop(ctx),
                Key::Backspace | Key::Delete if held.is_none() => {
                    keys.clear(action, slot);
                    self.stop(ctx);
                }
                _ => {
                    let chord = Chord::from_event(key, physical, held);
                    if let Some(why) = keys.refusal(action, slot, chord) {
                        waiting.refused = Some((chord, why));
                    } else {
                        keys.assign(action, slot, chord);
                        self.stop(ctx);
                    }
                }
            }
        }
    }
}

impl PlayerApp {
    /// The keys the main window answers to on every page.
    pub(super) fn read_keys(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.focused) {
            // Window switches can lose key-up events.
            self.key_change.stop(ctx);
            self.key_change.captured.clear();
            return;
        }
        // A menu or modal may be open without a single focused widget.
        let overlay =
            egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer().is_some());
        if overlay
            || self.shell.page != shell::Page::Settings
            || self.settings_section != SettingsSection::Shortcuts
            || !self.settings_query.trim().is_empty()
        {
            self.key_change.stop(ctx);
        }
        if self.key_change.waiting.is_some() {
            self.key_change.record(ctx, &mut self.preferences.shortcuts);
            return;
        }
        if overlay || self.timeline_dragging {
            if !self.key_change.captured.is_empty() {
                self.key_change.filter(ctx, |_| KeyUse::Keep);
            }
        } else {
            self.transport_shortcuts(ctx);
        }
        if !overlay {
            self.head_shortcuts(ctx);
        }
    }

    pub(super) fn draw_shortcuts_page(&mut self, ui: &mut Ui) {
        let [all, play, back, forward, previous, next] = form::cells(ui);
        let reset = tr::shortcuts_reset_all();
        let changed = self.preferences.shortcuts.changed() > 0;
        let [reset] = Setting::new(&tr::shortcuts_all(), &tr::shortcuts_all_note()).buttons(
            ui,
            all,
            [Button::new(&reset).enabled(changed)],
        );
        if reset.clicked() {
            self.preferences.shortcuts = Shortcuts::default();
        }
        for (cell, action) in [
            (play, Action::PlayPause),
            (back, Action::Backward),
            (forward, Action::Forward),
            (previous, Action::Previous),
            (next, Action::Next),
        ] {
            self.shortcut_row(ui, cell, action, "");
        }
        form::end_group(ui);
        let listener = tr::shortcuts_listener_hint();
        let pages = tr::shortcuts_pages_hint(shortcuts::held_label(egui::Modifiers::COMMAND));
        for (hint, group) in [
            (
                "",
                &[
                    Action::VolumeDown,
                    Action::VolumeUp,
                    Action::Mute,
                    Action::NextView,
                ][..],
            ),
            (
                &listener,
                &[
                    Action::TurnLeft,
                    Action::TurnRight,
                    Action::LookUp,
                    Action::LookDown,
                    Action::Recenter,
                    Action::Hold,
                ],
            ),
            (
                &pages,
                &[
                    Action::OpenAlbums,
                    Action::OpenSongs,
                    Action::OpenArtists,
                    Action::OpenPlaylists,
                    Action::OpenSearch,
                    Action::OpenFavourites,
                    Action::OpenStage,
                    Action::OpenSettings,
                ],
            ),
        ] {
            let mut cells = form::many(ui, group.len());
            for &action in group {
                self.shortcut_row(ui, cells.next(), action, hint);
            }
            form::end_group(ui);
        }
        fixed_keys(ui);
    }

    fn shortcut_row(&mut self, ui: &mut Ui, cell: Cell, action: Action, hint: &str) {
        let keys = &mut self.preferences.shortcuts;
        let change = &mut self.key_change;
        let name = action.name();
        let (note, ink) = note(change.at(action), action);
        let take_label = tr::shortcuts_take();
        let (mut take, mut reset) = (false, false);
        let mut setting = Setting::new(&name, &note).hint(hint);
        if let Some(ink) = ink {
            setting = setting.ink(ink);
        }
        let waiting = change.at(action).map(|waiting| waiting.slot);
        match change
            .at(action)
            .and_then(|waiting| waiting.refused.as_ref())
        {
            Some((_, Refusal::Taken(_))) => setting = setting.link(&take_label, &mut take),
            _ if waiting.is_none() && !keys.is_usual(action) => setting = setting.reset(&mut reset),
            _ => {}
        }
        let missing = tr::shortcuts_none();
        let press = waiting_label(ui);
        let labels: Vec<_> = keys
            .keys(action)
            .iter()
            .map(|key| key.map(Chord::label))
            .collect();
        let boxes: Vec<_> = labels
            .iter()
            .enumerate()
            .map(|(slot, label)| match label {
                _ if waiting == Some(slot) => KeyBox::Waiting(&press),
                Some(label) => KeyBox::Key(label),
                None => KeyBox::Missing(&missing),
            })
            .collect();
        let responses = setting.keys(ui, cell, &boxes);
        if let Some(slot) = waiting {
            // The arrows, Tab and Escape would otherwise move on from here.
            let id = responses[slot].id;
            ui.memory_mut(|memory| {
                memory.request_focus(id);
                memory.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
            let elsewhere =
                ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(cell.rect);
            if elsewhere {
                change.stop(ui.ctx());
            }
        }
        if let Some((slot, response)) = responses
            .iter()
            .enumerate()
            .find(|(_, response)| response.clicked())
        {
            change.stop(ui.ctx());
            if waiting != Some(slot) {
                change.waiting = Some(Waiting {
                    action,
                    slot,
                    refused: None,
                    id: response.id,
                    by_key: !response.clicked_by(egui::PointerButton::Primary),
                });
            }
            ui.ctx().request_repaint();
        }
        if reset {
            keys.reset(action);
        }
        if take
            && let Some(waiting) = &change.waiting
            && let Some((chord, Refusal::Taken(_))) = waiting.refused
        {
            keys.assign(action, waiting.slot, chord);
            change.stop(ui.ctx());
        }
    }
}

/// What the box says while it waits: the keys held down so far, if any.
fn waiting_label(ui: &Ui) -> String {
    let held = shortcuts::held_label(ui.input(|input| input.modifiers));
    if held.is_empty() {
        tr::shortcuts_press()
    } else {
        format!("{held} …")
    }
}

/// The line under an action's name: what it does or, while its key is being
/// changed, how that goes.
fn note(waiting: Option<&Waiting>, action: Action) -> (String, Option<Color32>) {
    let Some(waiting) = waiting else {
        return (action.note(), None);
    };
    let Some((chord, why)) = &waiting.refused else {
        let how = tr::shortcuts_recording(shortcuts::backspace_label());
        return (how, None);
    };
    let text = match why {
        Refusal::Reserved => tr::shortcuts_reserved(chord.label()),
        Refusal::Fine => tr::shortcuts_fine(),
        Refusal::Taken(bindings) => match bindings.as_slice() {
            // A turn can displace both the bare and shifted bindings. Name
            // the common key once so both actions fit beside the link.
            [(first, key), (second, _)] => {
                let (base, shifted) = if key == chord {
                    (first, second)
                } else {
                    (second, first)
                };
                tr::shortcuts_taken_pair(base.name(), chord.label(), shifted.name())
            }
            _ => bindings
                .iter()
                .map(|(other, key)| tr::shortcuts_taken(other.name(), key.label()))
                .collect::<Vec<_>>()
                .join(" · "),
        },
    };
    (text, Some(theme::WARNING))
}

/// The keys that stay with what they act on. They are listed under the others
/// to show what is taken.
fn fixed_keys(ui: &mut Ui) {
    let command = shortcuts::command_label;
    let lists = [
        (tr::shortcut_select_all(), command(Key::A)),
        (tr::shortcut_play_selected(), "Enter".to_owned()),
        (tr::shortcut_remove_selected(), "Delete".to_owned()),
    ];
    let zoom = format!("{} / {}", command(Key::Plus), command(Key::Minus));
    let window = [
        (tr::shortcut_dismiss(), "Esc".to_owned()),
        (tr::shortcut_zoom(), zoom),
        (tr::shortcut_quit(), command(Key::Q)),
    ];
    let pane = Cell::whole(ui.max_rect());
    let paired = form::paired(pane.rect);
    let titles = if paired {
        vec![tr::shortcuts_fixed_lists(), tr::shortcuts_fixed_window()]
    } else {
        vec![tr::shortcuts_fixed()]
    };
    for (half, title) in form::header(ui, titles.len()).into_iter().zip(&titles) {
        let at = pos2(half.left() + form::INSET, half.center().y);
        form::line(ui, at, half.right() - at.x, title, 11., theme::LABEL);
    }
    let rows: Vec<Vec<_>> = if paired {
        lists
            .into_iter()
            .zip(window)
            .map(|(a, b)| vec![a, b])
            .collect()
    } else {
        lists
            .into_iter()
            .chain(window)
            .map(|key| vec![key])
            .collect()
    };
    for row in rows {
        for (half, (name, key)) in form::table_row(ui, row.len()).into_iter().zip(row) {
            // Under the boxes of the keys that can be changed.
            let column = pane.at(half).slot(0);
            let at = pos2(half.left() + form::INSET, half.center().y);
            let ink = theme::TEXT_SECONDARY;
            form::line(ui, at, column.left() - at.x, &name, 11.5, ink);
            form::centred(ui, column, &key, 11.5, ink);
            let id = ui.id().with(("fixed-key", &name));
            let response = ui.interact(half, id, egui::Sense::hover());
            response.widget_info(|| {
                let words = format!("{name} {key}");
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, words)
            });
        }
    }
    form::end_group(ui);
}
