//! The keys the main window answers to, in one table. Playback, the listener
//! and the pages look theirs up here, the settings change it, and whatever
//! names a key on screen asks it, so a key has one meaning and no text an old
//! one.
//!
//! Keys that belong to a list, a dialog or a field are not in it. They stay
//! with what they act on, and [`Chord::reserved`] keeps them free.
use crate::i18n::tr;
use eframe::egui::{Key, Modifiers};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// The most keys one action has.
const SLOTS: usize = 2;

/// Something a key can ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    Backward,
    Forward,
    Previous,
    Next,
    VolumeDown,
    VolumeUp,
    Mute,
    /// The next of the stage's views.
    NextView,
    TurnLeft,
    TurnRight,
    LookUp,
    LookDown,
    Recenter,
    Hold,
    /// The pages, as the rail lists them. They come without a key.
    OpenAlbums,
    OpenSongs,
    OpenArtists,
    OpenPlaylists,
    OpenSearch,
    OpenFavourites,
    OpenStage,
    OpenSettings,
}

impl Action {
    /// In the order the settings list them.
    pub const ALL: [Self; 23] = [
        Self::PlayPause,
        Self::Backward,
        Self::Forward,
        Self::Previous,
        Self::Next,
        Self::VolumeDown,
        Self::VolumeUp,
        Self::Mute,
        Self::NextView,
        Self::TurnLeft,
        Self::TurnRight,
        Self::LookUp,
        Self::LookDown,
        Self::Recenter,
        Self::Hold,
        Self::OpenAlbums,
        Self::OpenSongs,
        Self::OpenArtists,
        Self::OpenPlaylists,
        Self::OpenSearch,
        Self::OpenFavourites,
        Self::OpenStage,
        Self::OpenSettings,
    ];

    /// What it is saved under.
    const fn id(self) -> &'static str {
        match self {
            Self::PlayPause => "play-pause",
            Self::Backward => "backward",
            Self::Forward => "forward",
            Self::Previous => "previous",
            Self::Next => "next",
            Self::VolumeDown => "volume-down",
            Self::VolumeUp => "volume-up",
            Self::Mute => "mute",
            Self::NextView => "next-view",
            Self::TurnLeft => "turn-left",
            Self::TurnRight => "turn-right",
            Self::LookUp => "look-up",
            Self::LookDown => "look-down",
            Self::Recenter => "recenter",
            Self::Hold => "hold",
            Self::OpenAlbums => "open-albums",
            Self::OpenSongs => "open-songs",
            Self::OpenArtists => "open-artists",
            Self::OpenPlaylists => "open-playlists",
            Self::OpenSearch => "open-search",
            Self::OpenFavourites => "open-favourites",
            Self::OpenStage => "open-stage",
            Self::OpenSettings => "open-settings",
        }
    }

    /// Whether it turns the listener. Holding Shift then takes the fine step,
    /// so Shift cannot be part of its key.
    pub const fn turns(self) -> bool {
        matches!(
            self,
            Self::TurnLeft | Self::TurnRight | Self::LookUp | Self::LookDown
        )
    }

    /// How many keys it has room for.
    pub const fn slots(self) -> usize {
        match self {
            Self::PlayPause => SLOTS,
            _ => 1,
        }
    }

    const fn usual(self) -> [Option<Chord>; SLOTS] {
        let first = match self {
            Self::PlayPause => {
                return [Some(Chord::bare(Key::Space)), Some(Chord::bare(Key::K))];
            }
            Self::Backward => Chord::bare(Key::J),
            Self::Forward => Chord::bare(Key::L),
            Self::Previous => Chord::command(Key::ArrowLeft),
            Self::Next => Chord::command(Key::ArrowRight),
            Self::VolumeDown => Chord::command(Key::ArrowDown),
            Self::VolumeUp => Chord::command(Key::ArrowUp),
            Self::Mute => Chord::bare(Key::M),
            Self::NextView => Chord::bare(Key::V),
            Self::TurnLeft => Chord::bare(Key::ArrowLeft),
            Self::TurnRight => Chord::bare(Key::ArrowRight),
            Self::LookUp => Chord::bare(Key::ArrowUp),
            Self::LookDown => Chord::bare(Key::ArrowDown),
            Self::Recenter => Chord::bare(Key::R),
            Self::Hold => Chord::bare(Key::H),
            Self::OpenAlbums
            | Self::OpenSongs
            | Self::OpenArtists
            | Self::OpenPlaylists
            | Self::OpenSearch
            | Self::OpenFavourites
            | Self::OpenStage
            | Self::OpenSettings => return [None; SLOTS],
        };
        [Some(first), None]
    }

    /// What stands against a key for it, whatever the others have.
    fn unfit(self, chord: Chord) -> Option<Refusal> {
        if chord.reserved() {
            Some(Refusal::Reserved)
        } else if self.turns() && chord.held.shift {
            Some(Refusal::Fine)
        } else {
            None
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::PlayPause => tr::shortcut_play_pause(),
            Self::Backward => tr::shortcut_backward(),
            Self::Forward => tr::shortcut_forward(),
            Self::Previous => tr::shortcut_previous(),
            Self::Next => tr::shortcut_next(),
            Self::VolumeDown => tr::shortcut_volume_down(),
            Self::VolumeUp => tr::shortcut_volume_up(),
            Self::Mute => tr::shortcut_mute(),
            Self::NextView => tr::shortcut_next_view(),
            Self::TurnLeft => tr::shortcut_turn_left(),
            Self::TurnRight => tr::shortcut_turn_right(),
            Self::LookUp => tr::shortcut_look_up(),
            Self::LookDown => tr::shortcut_look_down(),
            Self::Recenter => tr::shortcut_recenter(),
            Self::Hold => tr::shortcut_hold(),
            Self::OpenAlbums => tr::shortcut_go_to(tr::nav_albums()),
            Self::OpenSongs => tr::shortcut_go_to(tr::nav_songs()),
            Self::OpenArtists => tr::shortcut_go_to(tr::nav_artists()),
            Self::OpenPlaylists => tr::shortcut_go_to(tr::nav_playlists()),
            Self::OpenSearch => tr::shortcut_go_to(tr::nav_search()),
            Self::OpenFavourites => tr::shortcut_go_to(tr::nav_favourites()),
            Self::OpenStage => tr::shortcut_go_to(tr::nav_stage()),
            Self::OpenSettings => tr::shortcut_go_to(tr::nav_settings()),
        }
    }

    pub fn note(self) -> String {
        match self {
            Self::PlayPause => tr::shortcut_play_pause_note(),
            Self::Backward => tr::shortcut_backward_note(),
            Self::Forward => tr::shortcut_forward_note(),
            Self::Previous => tr::shortcut_previous_note(),
            Self::Next => tr::shortcut_next_note(),
            Self::VolumeDown | Self::VolumeUp => tr::shortcut_volume_note(),
            Self::Mute => tr::shortcut_mute_note(),
            Self::NextView => tr::shortcut_next_view_note(),
            Self::TurnLeft | Self::TurnRight => tr::shortcut_turn_note(),
            Self::LookUp | Self::LookDown => tr::shortcut_look_note(),
            Self::Recenter => tr::shortcut_recenter_note(),
            Self::Hold => tr::shortcut_hold_note(),
            Self::OpenAlbums => tr::shortcut_albums_note(),
            Self::OpenSongs => tr::shortcut_songs_note(),
            Self::OpenArtists => tr::shortcut_artists_note(),
            Self::OpenPlaylists => tr::shortcut_playlists_note(),
            Self::OpenSearch => tr::shortcut_search_note(),
            Self::OpenFavourites => tr::shortcut_favourites_note(),
            Self::OpenStage => tr::shortcut_stage_note(),
            Self::OpenSettings => tr::shortcut_settings_note(),
        }
    }
}

/// For punctuation that changes its logical key with Shift, use the reported
/// key position. Fall back to egui's US positions only when none is supplied.
fn shifted_position(key: Key, physical: Option<Key>) -> Key {
    let fallback = match key {
        Key::Colon => Key::Semicolon,
        Key::Pipe => Key::Backslash,
        Key::Questionmark => Key::Slash,
        Key::Exclamationmark => Key::Num1,
        Key::OpenCurlyBracket => Key::OpenBracket,
        Key::CloseCurlyBracket => Key::CloseBracket,
        Key::Plus => Key::Equals,
        _ => return key,
    };
    physical.unwrap_or(fallback)
}

/// A key, and what is held down with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    key: Key,
    held: Modifiers,
}

impl Chord {
    const fn bare(key: Key) -> Self {
        Self {
            key,
            held: Modifiers::NONE,
        }
    }

    const fn command(key: Key) -> Self {
        Self {
            key,
            held: Modifiers::COMMAND,
        }
    }

    /// As a key event reports it, in the one form that two of them are
    /// compared in.
    pub fn from_event(key: Key, physical: Option<Key>, held: Modifiers) -> Self {
        // Control is a key of its own only on a Mac. Elsewhere it is the
        // command key, and an event reports it as both.
        let ctrl = held.ctrl && (held.mac_cmd || !held.command);
        // Shift+/ must mean the same thing when checking for conflicts and
        // when dispatching a press. Command+Plus belongs to egui on any layout.
        let key = if held.shift && !(held.command && key == Key::Plus) {
            shifted_position(key, physical)
        } else {
            key
        };
        Self {
            key,
            held: Modifiers {
                ctrl,
                mac_cmd: false,
                ..held
            },
        }
    }

    /// The same key without Shift, if it was held.
    fn coarse(self) -> Option<Self> {
        self.held.shift.then_some(Self {
            key: self.key,
            held: Modifiers {
                shift: false,
                ..self.held
            },
        })
    }

    /// Whether a text field has a use for it while someone types. What is
    /// held with Command writes nothing, but it moves the cursor and undoes.
    pub fn belongs_to_text(self) -> bool {
        match self.key {
            Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::Home
            | Key::End
            | Key::Y
            | Key::Z => true,
            key => !self.held.command && !(Key::F1..=Key::F35).contains(&key),
        }
    }

    /// Lists, dialogs and fields go by these keys, and egui itself by the
    /// ones for the interface's size and for quitting.
    pub fn reserved(self) -> bool {
        match self.key {
            Key::Escape
            | Key::Enter
            | Key::Tab
            | Key::Backspace
            | Key::Delete
            | Key::Copy
            | Key::Cut
            | Key::Paste => true,
            // Both song and playlist tables accept Control+A on a Mac too.
            Key::A => self.held.command || self.held.ctrl,
            Key::C
            | Key::V
            | Key::X
            | Key::Q
            | Key::Plus
            | Key::Equals
            | Key::Minus
            | Key::Num0 => self.held.command,
            _ => false,
        }
    }

    /// As it is saved, the same on every system and in every language.
    fn saved(self) -> String {
        let mut text = String::new();
        for (held, name) in [
            (self.held.ctrl, "Control+"),
            (self.held.alt, "Alt+"),
            (self.held.shift, "Shift+"),
            (self.held.command, "Command+"),
        ] {
            if held {
                text.push_str(name);
            }
        }
        text + self.key.name()
    }

    fn parse(text: &str) -> Option<Self> {
        let mut held = Modifiers::NONE;
        let mut parts = text.split('+');
        let key = Key::from_name(parts.next_back()?)?;
        for part in parts {
            match part {
                "Control" => held.ctrl = true,
                "Alt" => held.alt = true,
                "Shift" => held.shift = true,
                "Command" => held.command = true,
                _ => return None,
            }
        }
        Some(Self { key, held })
    }

    /// As it is printed on the keyboard.
    pub fn label(self) -> String {
        self.label_on(MAC)
    }

    fn label_on(self, mac: bool) -> String {
        let key = match self.key {
            Key::Space => tr::shortcut_key_space(),
            Key::ArrowLeft => "←".to_owned(),
            Key::ArrowRight => "→".to_owned(),
            Key::ArrowUp => "↑".to_owned(),
            Key::ArrowDown => "↓".to_owned(),
            Key::PageUp => "Page Up".to_owned(),
            Key::PageDown => "Page Down".to_owned(),
            Key::Quote => "'".to_owned(),
            key => key.symbol_or_name().to_owned(),
        };
        let mut words = held_words(self.held, mac);
        words.push(&key);
        words.join(" ")
    }
}

const MAC: bool = cfg!(target_os = "macos");

/// The names of the keys held down, in the order the system writes them. The
/// interface's font has the sign for Command and not those for the others.
fn held_words(held: Modifiers, mac: bool) -> Vec<&'static str> {
    let names = if mac {
        [
            (held.ctrl, "Control"),
            (held.alt, "Option"),
            (held.shift, "Shift"),
            (held.command, "⌘"),
        ]
    } else {
        [
            (held.ctrl || held.command, "Ctrl"),
            (held.alt, "Alt"),
            (held.shift, "Shift"),
            (false, ""),
        ]
    };
    names
        .into_iter()
        .filter_map(|(held, name)| held.then_some(name))
        .collect()
}

/// What is held down before the key itself is pressed.
pub fn held_label(held: Modifiers) -> String {
    held_words(held, MAC).join(" ")
}

/// The name of a key that is not in the table, held with Command or Ctrl.
pub fn command_label(key: Key) -> String {
    Chord::command(key).label()
}

/// The name of the key above Enter.
pub fn backspace_label() -> String {
    if MAC {
        tr::shortcut_key_backspace_mac()
    } else {
        tr::shortcut_key_backspace()
    }
}

/// Why an action cannot have a key.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A list, a dialog or the window itself goes by it.
    Reserved,
    /// Shift is the fine step of a turn.
    Fine,
    /// Every binding that would be removed, including a turn's fine step.
    Taken(Vec<(Action, Chord)>),
}

/// Which keys every action has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcuts([[Option<Chord>; SLOTS]; Action::ALL.len()]);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(Action::ALL.map(Action::usual))
    }
}

/// Whether one press would answer to both.
fn clash((action, key): (Action, Chord), (other, theirs): (Action, Chord)) -> bool {
    key == theirs
        || action.turns() && theirs.coarse() == Some(key)
        || other.turns() && key.coarse() == Some(theirs)
}

impl Shortcuts {
    pub fn keys(&self, action: Action) -> &[Option<Chord>] {
        &self.0[action as usize][..action.slots()]
    }

    /// Whether the action still has the keys it came with.
    pub fn is_usual(&self, action: Action) -> bool {
        self.0[action as usize] == action.usual()
    }

    /// How many actions have been given other keys.
    pub fn changed(&self) -> usize {
        Action::ALL
            .into_iter()
            .filter(|&action| !self.is_usual(action))
            .count()
    }

    /// What a key event asks for, and whether it is the fine step of a turn.
    pub fn asked(
        &self,
        key: Key,
        physical: Option<Key>,
        held: Modifiers,
    ) -> Option<(Action, bool)> {
        self.find(Chord::from_event(key, physical, held))
    }

    fn find(&self, pressed: Chord) -> Option<(Action, bool)> {
        let of = |key: Chord| {
            Action::ALL
                .into_iter()
                .find(|&action| self.keys(action).contains(&Some(key)))
        };
        if let Some(action) = of(pressed) {
            return Some((action, false));
        }
        let turn = of(pressed.coarse()?).filter(|action| action.turns());
        turn.map(|action| (action, true))
    }

    /// The places elsewhere in the table that this key would answer to too.
    fn clashes(&self, action: Action, slot: usize, chord: Chord) -> Vec<(Action, usize, Chord)> {
        let mut places = Vec::new();
        for other in Action::ALL {
            for (index, theirs) in self.keys(other).iter().enumerate() {
                if (other, index) != (action, slot)
                    && let Some(theirs) = theirs
                    && clash((action, chord), (other, *theirs))
                {
                    places.push((other, index, *theirs));
                }
            }
        }
        places
    }

    /// What stands against giving the action this key.
    pub fn refusal(&self, action: Action, slot: usize, chord: Chord) -> Option<Refusal> {
        action.unfit(chord).or_else(|| {
            let conflicts: Vec<_> = self
                .clashes(action, slot, chord)
                .into_iter()
                .map(|(other, _, key)| (other, key))
                .collect();
            (!conflicts.is_empty()).then_some(Refusal::Taken(conflicts))
        })
    }

    /// Give the action this key. Whatever had it goes without one.
    pub fn assign(&mut self, action: Action, slot: usize, chord: Chord) {
        for (other, index, _) in self.clashes(action, slot, chord) {
            self.0[other as usize][index] = None;
        }
        self.0[action as usize][slot] = Some(chord);
    }

    pub fn clear(&mut self, action: Action, slot: usize) {
        self.0[action as usize][slot] = None;
    }

    /// Replay only edits made while the library loaded. Recovery may have
    /// supplied a different set of keys for the untouched slots.
    pub fn apply_edits(&mut self, initial: &Self, edited: &Self) {
        for action in Action::ALL {
            for (slot, &key) in edited.keys(action).iter().enumerate() {
                if key != initial.keys(action)[slot] {
                    match key {
                        Some(chord) => self.assign(action, slot, chord),
                        None => self.clear(action, slot),
                    }
                }
            }
        }
    }

    /// Back to the keys it came with, also where another action has one of
    /// them by now.
    pub fn reset(&mut self, action: Action) {
        self.0[action as usize] = [None; SLOTS];
        for (slot, chord) in action.usual().into_iter().enumerate() {
            if let Some(chord) = chord {
                self.assign(action, slot, chord);
            }
        }
    }

    /// The first of an action's keys, for a text to name.
    pub fn label(&self, action: Action) -> Option<String> {
        let mut keys = self.keys(action).iter().copied().flatten();
        keys.next().map(Chord::label)
    }

    /// What a control does and, after it, the keys that do the same.
    pub fn hint<const N: usize>(&self, text: &str, actions: [Action; N]) -> String {
        let keys: Vec<_> = actions
            .into_iter()
            .filter_map(|action| self.label(action))
            .collect();
        if keys.is_empty() {
            text.to_owned()
        } else {
            tr::shortcut_hint(keys.join(" / "), text)
        }
    }

    /// The saved keys over the usual ones. An action whose keys this version
    /// cannot read or would not take keeps its own, and those give way to
    /// whatever was chosen for another.
    fn restored(saved: &BTreeMap<String, Vec<Option<String>>>) -> Self {
        let mut keys = Self::default();
        let mut chosen = Vec::new();
        for action in Action::ALL {
            let Some(texts) = saved.get(action.id()) else {
                continue;
            };
            let read: Option<Vec<_>> = texts
                .iter()
                .take(action.slots())
                .map(|text| match text {
                    None => Some(None),
                    Some(text) => Chord::parse(text)
                        .filter(|&key| action.unfit(key).is_none())
                        .map(Some),
                })
                .collect();
            if let Some(read) = read {
                keys.0[action as usize] = [None; SLOTS];
                chosen.push((action, read));
            }
        }
        for (action, read) in chosen {
            for (slot, chord) in read.into_iter().enumerate() {
                if let Some(chord) = chord {
                    keys.assign(action, slot, chord);
                }
            }
        }
        keys
    }
}

/// Only what was changed is saved, so that the rest can follow this program.
impl Serialize for Shortcuts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            Action::ALL
                .into_iter()
                .filter(|&action| !self.is_usual(action))
                .map(|action| {
                    let keys = self.keys(action).iter();
                    let keys: Vec<_> = keys.map(|key| key.map(Chord::saved)).collect();
                    (action.id(), keys)
                }),
        )
    }
}

impl<'de> Deserialize<'de> for Shortcuts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        BTreeMap::deserialize(deserializer).map(|saved| Self::restored(&saved))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(names: &[&str]) -> Modifiers {
        let mut held = Modifiers::NONE;
        for name in names {
            match *name {
                "alt" => held.alt = true,
                "shift" => held.shift = true,
                "command" => held.command = true,
                "ctrl" => held.ctrl = true,
                "mac" => held.mac_cmd = true,
                _ => unreachable!(),
            }
        }
        held
    }

    fn key(key: Key, names: &[&str]) -> Chord {
        Chord::from_event(key, None, held(names))
    }

    #[test]
    fn every_usual_key_is_free_and_asks_for_one_thing() {
        let keys = Shortcuts::default();
        for (index, action) in Action::ALL.into_iter().enumerate() {
            assert_eq!(action as usize, index);
            assert!(keys.is_usual(action));
            assert_eq!(
                Action::ALL.iter().filter(|a| a.id() == action.id()).count(),
                1
            );
            for (slot, chord) in keys.keys(action).iter().enumerate() {
                // Only the pages come without a key.
                let page = index >= Action::OpenAlbums as usize;
                assert_eq!(chord.is_none(), page, "{action:?}");
                if let Some(chord) = *chord {
                    assert_eq!(keys.refusal(action, slot, chord), None, "{action:?}");
                    assert_eq!(keys.find(chord), Some((action, false)));
                }
            }
        }
        assert_eq!(keys.changed(), 0);
        for (pressed, action) in [
            (key(Key::Space, &[]), Action::PlayPause),
            (key(Key::K, &[]), Action::PlayPause),
            (key(Key::J, &[]), Action::Backward),
            (key(Key::L, &[]), Action::Forward),
            (key(Key::ArrowLeft, &["command"]), Action::Previous),
            (key(Key::ArrowRight, &["command"]), Action::Next),
            (key(Key::ArrowDown, &["command"]), Action::VolumeDown),
            (key(Key::ArrowUp, &["command"]), Action::VolumeUp),
            (key(Key::M, &[]), Action::Mute),
            (key(Key::V, &[]), Action::NextView),
            (key(Key::ArrowLeft, &[]), Action::TurnLeft),
            (key(Key::R, &[]), Action::Recenter),
            (key(Key::H, &[]), Action::Hold),
        ] {
            assert_eq!(keys.find(pressed), Some((action, false)));
        }
    }

    /// The modifiers of one press differ between the systems, and between
    /// them and a test.
    #[test]
    fn a_press_is_the_same_on_every_system() {
        let next = key(Key::ArrowRight, &["command"]);
        assert_eq!(key(Key::ArrowRight, &["command", "ctrl"]), next);
        assert_eq!(key(Key::ArrowRight, &["command", "mac"]), next);
        // Control on a Mac is another key, with Command or without it.
        for names in [&["ctrl"][..], &["ctrl", "command", "mac"]] {
            let other = key(Key::ArrowRight, names);
            assert!(other.held.ctrl && other != next);
            assert_eq!(Shortcuts::default().find(other), None);
        }
        // A dedicated question-mark key is distinct from Shift+/.
        assert_eq!(
            key(Key::Questionmark, &["shift"]),
            key(Key::Slash, &["shift"])
        );
        assert_ne!(
            key(Key::Questionmark, &["shift"]),
            key(Key::Questionmark, &[])
        );
        assert_ne!(key(Key::Num1, &["shift"]), key(Key::Num1, &[]));
    }

    #[test]
    fn only_a_turn_has_a_fine_step() {
        let keys = Shortcuts::default();
        let shift = |key_, more: &[&str]| key(key_, &[&["shift"], more].concat());
        assert_eq!(
            keys.find(shift(Key::ArrowUp, &[])),
            Some((Action::LookUp, true))
        );
        assert_eq!(keys.find(shift(Key::R, &[])), None);
        assert_eq!(keys.find(shift(Key::ArrowLeft, &["command"])), None);
        assert_eq!(keys.find(key(Key::ArrowLeft, &["alt"])), None);

        // Shift makes another key of this one, but it is still the same one.
        let mut keys = keys;
        keys.assign(Action::TurnLeft, 0, key(Key::Slash, &[]));
        keys.assign(Action::Next, 0, key(Key::Num1, &[]));
        let shift = |typed, place| keys.asked(typed, Some(place), held(&["shift"]));
        assert_eq!(
            shift(Key::Questionmark, Key::Slash),
            Some((Action::TurnLeft, true))
        );
        assert_eq!(shift(Key::Exclamationmark, Key::Num1), None);
        // A different layout reports the same sign at a different position.
        assert_eq!(
            shift(Key::Exclamationmark, Key::Slash),
            Some((Action::TurnLeft, true))
        );
        // By their place alone, keys mean nothing.
        assert_eq!(shift(Key::Q, Key::Slash), None);
    }

    /// What a text field does not write, move or undo with goes on working
    /// while someone types.
    #[test]
    fn a_text_field_has_a_use_for_most_keys_but_not_for_all() {
        for (chord, text) in [
            (key(Key::S, &[]), true),
            (key(Key::S, &["shift"]), true),
            // On a Mac these write signs and move the cursor.
            (key(Key::S, &["alt"]), true),
            (key(Key::F, &["ctrl"]), true),
            (key(Key::Space, &[]), true),
            (key(Key::ArrowLeft, &["command"]), true),
            (key(Key::End, &["command", "shift"]), true),
            (key(Key::Z, &["command"]), true),
            (key(Key::Num1, &["command"]), false),
            (key(Key::F, &["command", "shift"]), false),
            (key(Key::Comma, &["command", "alt"]), false),
            (key(Key::F1, &[]), false),
            (key(Key::F12, &["shift"]), false),
            (key(Key::F35, &[]), false),
        ] {
            assert_eq!(chord.belongs_to_text(), text, "{chord:?}");
        }
    }

    #[test]
    fn a_key_that_means_something_else_is_refused_until_it_is_moved() {
        let mut keys = Shortcuts::default();
        let refused = |keys: &Shortcuts, action, chord| keys.refusal(action, 0, chord);
        for (chord, why) in [
            (key(Key::Escape, &[]), Refusal::Reserved),
            (key(Key::Tab, &["command"]), Refusal::Reserved),
            (key(Key::A, &["command"]), Refusal::Reserved),
            (key(Key::A, &["ctrl"]), Refusal::Reserved),
            (key(Key::Q, &["command", "shift"]), Refusal::Reserved),
            (
                key(Key::J, &[]),
                Refusal::Taken(vec![(Action::Backward, key(Key::J, &[]))]),
            ),
            // The other place of the same action, too.
            (
                key(Key::K, &[]),
                Refusal::Taken(vec![(Action::PlayPause, key(Key::K, &[]))]),
            ),
            // Shift with a turn's key is that turn's fine step.
            (
                key(Key::ArrowUp, &["shift"]),
                Refusal::Taken(vec![(Action::LookUp, key(Key::ArrowUp, &[]))]),
            ),
        ] {
            assert_eq!(refused(&keys, Action::PlayPause, chord), Some(why));
        }
        assert_eq!(refused(&keys, Action::PlayPause, key(Key::A, &[])), None);
        assert_eq!(
            refused(&keys, Action::TurnLeft, key(Key::W, &["shift"])),
            Some(Refusal::Fine)
        );
        keys.assign(Action::Next, 0, key(Key::W, &["shift"]));
        assert_eq!(
            refused(&keys, Action::TurnLeft, key(Key::W, &[])),
            Some(Refusal::Taken(vec![(
                Action::Next,
                key(Key::W, &["shift"])
            )]))
        );
        // Its own key again changes nothing.
        let own = key(Key::W, &["shift"]);
        assert_eq!(refused(&keys, Action::Next, own), None);

        keys.assign(Action::Forward, 0, key(Key::J, &[]));
        assert_eq!(keys.keys(Action::Backward), [None]);
        assert_eq!(keys.find(key(Key::J, &[])), Some((Action::Forward, false)));
        assert_eq!(keys.find(key(Key::L, &[])), None);
        keys.assign(Action::PlayPause, 0, key(Key::K, &[]));
        assert_eq!(keys.keys(Action::PlayPause), [Some(key(Key::K, &[])), None]);
        assert_eq!(keys.changed(), 4);
        // Going back takes the key from whatever has it by now.
        keys.reset(Action::Backward);
        assert!(keys.is_usual(Action::Backward));
        assert_eq!(keys.keys(Action::Forward), [None]);
        keys.clear(Action::Hold, 0);
        assert_eq!(keys.label(Action::Hold), None);
        assert_eq!(keys.hint("Hold", [Action::Hold]), "Hold");
        assert_eq!(keys.hint("Back", [Action::Backward]), "Back (J)");
        let two = [Action::Hold, Action::Mute, Action::Recenter];
        assert_eq!(keys.hint("Both", two), "Both (M / R)");
        for action in Action::ALL {
            keys.reset(action);
        }
        assert_eq!(keys, Shortcuts::default());
    }

    #[test]
    fn only_changes_are_saved_and_what_cannot_be_read_stays_usual() {
        let read = |text: &str| serde_json::from_str::<Shortcuts>(text).unwrap();
        let write = |keys: &Shortcuts| serde_json::to_string(keys).unwrap();
        let mut keys = Shortcuts::default();
        assert_eq!(write(&keys), "{}");
        // Two that changed places, one that was taken away and one with every
        // modifier.
        keys.assign(Action::Backward, 0, key(Key::L, &[]));
        keys.assign(Action::Forward, 0, key(Key::J, &[]));
        keys.clear(Action::PlayPause, 1);
        let all = key(Key::Plus, &["alt", "ctrl", "command", "mac"]);
        keys.assign(Action::Hold, 0, all);
        let text = write(&keys);
        assert_eq!(
            text,
            r#"{"play-pause":["Space",null],"backward":["L"],"forward":["J"],"hold":["Control+Alt+Command+Plus"]}"#
        );
        // The plus sign with Command belongs to the interface's size.
        let mut expected = keys;
        expected.reset(Action::Hold);
        assert_eq!(read(&text), expected);
        assert_eq!(read(&write(&expected)), expected);

        let usual = Shortcuts::default();
        for text in [
            r#"{"next":["Hyper+Right"]}"#,
            r#"{"next":["NoSuchKey"]}"#,
            r#"{"next":["Escape"]}"#,
            r#"{"next":["Control+A"]}"#,
            r#"{"look-up":["Shift+W"]}"#,
            r#"{"teleport":["T"]}"#,
        ] {
            assert_eq!(read(text), usual, "{text}");
        }
        // A page has a key only as long as it is given one.
        let mut keys = usual;
        keys.assign(Action::OpenSearch, 0, key(Key::F, &["command"]));
        assert_eq!(write(&keys), r#"{"open-search":["Command+F"]}"#);
        assert_eq!(read(&write(&keys)), keys);
        keys.reset(Action::OpenSearch);
        assert_eq!((keys.keys(Action::OpenSearch), keys), (&[None][..], usual));
        // A key of the listener's choice comes before a usual one.
        let keys = read(r#"{"next":["J"]}"#);
        assert_eq!(keys.find(key(Key::J, &[])), Some((Action::Next, false)));
        assert_eq!(keys.keys(Action::Backward), [None]);
        // One key for two actions is no longer possible, whoever wrote it.
        let keys = read(r#"{"next":["N"],"previous":["N"]}"#);
        assert_eq!(keys.find(key(Key::N, &[])), Some((Action::Next, false)));
        assert_eq!(keys.keys(Action::Previous), [None]);
    }

    #[test]
    fn every_key_reads_back_from_its_saved_name() {
        for &one in Key::ALL {
            for names in [&[][..], &["alt"], &["shift", "command"]] {
                let chord = key(one, names);
                assert_eq!(Chord::parse(&chord.saved()), Some(chord), "{one:?}");
            }
        }
    }

    #[test]
    fn keys_go_by_the_names_on_the_keyboard() {
        for (chord, windows, mac) in [
            (key(Key::ArrowLeft, &["command"]), "Ctrl ←", "⌘ ←"),
            (
                key(Key::K, &["command", "shift", "alt"]),
                "Ctrl Alt Shift K",
                "Option Shift ⌘ K",
            ),
            (key(Key::Space, &[]), "Space", "Space"),
            (key(Key::PageDown, &[]), "Page Down", "Page Down"),
            (key(Key::Quote, &[]), "'", "'"),
            (key(Key::Num5, &[]), "5", "5"),
        ] {
            assert_eq!(chord.label_on(false), windows);
            assert_eq!(chord.label_on(true), mac);
        }
        let both = key(Key::K, &["ctrl", "command", "mac"]);
        assert_eq!(both.label_on(true), "Control ⌘ K");
        // What a Windows keyboard reports before the key itself.
        assert_eq!(
            held_words(held(&["ctrl", "command", "shift"]), false),
            ["Ctrl", "Shift"]
        );
    }
}
