//! Settings → Shortcuts: changing a key, what can stand in the way of it, and
//! what is said about the keys elsewhere.
use super::*;
use crate::app::settings_form as form;
use crate::app::settings_window::SIDEBAR_WIDTH;
use crate::shortcuts::{Action, Shortcuts};
use egui::{Event, Key, Modifiers, PointerButton, vec2};

pub(super) struct Window {
    pub app: PlayerApp,
    pub ctx: egui::Context,
    time: f64,
    pub size: egui::Vec2,
    focused: bool,
    /// Whether the window answered to the last key before it drew anything.
    answered: bool,
    dir: tempfile::TempDir,
}

impl Window {
    fn before_boot(dir: tempfile::TempDir) -> Self {
        let (mut app, ctx) = open(dir.path());
        ctx.enable_accesskit();
        crate::theme::install(&ctx);
        app.shell.page = shell::Page::Settings;
        app.settings_section = SettingsSection::Shortcuts;
        Self {
            app,
            ctx,
            time: 0.,
            size: vec2(1180., 760.),
            focused: true,
            answered: false,
            dir,
        }
    }

    pub fn new() -> Self {
        let mut window = Self::before_boot(tempfile::tempdir().unwrap());
        settle(&mut window.app, &window.ctx);
        // The listener's keys answer where this program turns the sound.
        let mut settings = window.app.output.settings().clone();
        settings.null_output = true;
        settings.mode = crate::backend::SpatialBackendKind::SafBinaural;
        settings.head_source = crate::head_tracking::HeadSource::Manual;
        window.app.output.install_settings(settings);
        window.draw(vec![]);
        window.draw(vec![]);
        window
    }

    pub fn draw(&mut self, mut events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.05;
        let held = events.iter().rev().find_map(|event| match event {
            Event::Key { modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        events.insert(0, Event::ModifiersChanged(held.unwrap_or_default()));
        let pressed = |event: &Event| matches!(event, Event::Key { pressed: true, .. });
        let asked = events.iter().any(pressed);
        let (app, answered) = (&mut self.app, &mut self.answered);
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                focused: self.focused,
                ..Default::default()
            },
            |ui| {
                app.read_keys(ui.ctx());
                if asked {
                    *answered = !ui.input(|input| input.events.iter().any(pressed));
                }
                draw_window(app, ui);
            },
        );
        output.textures_delta.clear();
        output
    }

    pub fn wait(&mut self, seconds: f64) -> egui::FullOutput {
        self.time += seconds;
        self.draw(vec![])
    }

    /// A key pressed and let go, and the pass that shows what came of it.
    pub fn press(&mut self, key: Key, held: Modifiers) -> egui::FullOutput {
        for pressed in [true, false] {
            self.draw(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: held,
            }]);
        }
        self.draw(vec![])
    }

    /// Whether this key does anything on every page.
    pub fn answers(&mut self, key: Key, held: Modifiers) -> bool {
        self.press(key, held);
        self.answered
    }

    pub fn click_at(&mut self, pos: egui::Pos2) -> egui::FullOutput {
        for pressed in [true, false] {
            self.draw(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        // Past the time in which one more press makes a double click.
        self.time += 1.;
        self.draw(vec![])
    }

    /// A press on whatever has this accessible name.
    pub fn click(&mut self, label: &str) -> egui::FullOutput {
        let output = self.draw(vec![]);
        self.click_at(named(&output, label))
    }

    fn keys(&self) -> Shortcuts {
        self.app.preferences.shortcuts
    }

    pub fn label(&self, action: Action) -> Option<String> {
        self.keys().label(action)
    }

    /// The keys have turned the listener this far to the left, and the tracker
    /// is there too. A step goes on from where it says they face.
    #[cfg(macinrender_output)]
    #[track_caller]
    fn turned(&self, yaw: f32) {
        let near = |angle: f32| (angle - yaw).abs() < 0.01;
        let asked = self.app.preferences.manual_head[0];
        assert!(near(asked), "{asked} instead of {yaw}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !near(self.app.output.head_snapshot().pose.euler()[0]) {
            assert!(Instant::now() < deadline, "the tracker never got to {yaw}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The middle of a button of the playback bar, whether it can be used or not.
#[allow(clippy::cast_possible_truncation, reason = "screen coordinates")]
pub(super) fn middle(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    let update = output.platform_output.accesskit_update.as_ref();
    let nodes = &update.expect("accesskit enabled").nodes;
    let found = nodes.iter().filter(|(_, node)| node.label() == Some(label));
    let bounds = found.filter_map(|(_, node)| node.bounds());
    let bar = bounds
        .max_by(|a, b| a.y0.total_cmp(&b.y0))
        .expect("a button");
    egui::pos2(
        bar.x0.midpoint(bar.x1) as f32,
        bar.y0.midpoint(bar.y1) as f32,
    )
}

pub(super) fn says(output: &egui::FullOutput, text: &str) -> bool {
    painted_text(output).iter().any(|(said, ..)| said == text)
}

/// Whether something on the page goes by this name, whatever its state.
fn has(output: &egui::FullOutput, label: &str) -> bool {
    let update = output.platform_output.accesskit_update.as_ref();
    let nodes = &update.expect("accesskit enabled").nodes;
    nodes.iter().any(|(_, node)| node.label() == Some(label))
}

/// The key that a screen reader names for a button.
pub(super) fn key_of(output: &egui::FullOutput, button: &str) -> Option<String> {
    let update = output.platform_output.accesskit_update.as_ref();
    let nodes = &update.expect("accesskit enabled").nodes;
    let named = |node: &&egui::accesskit::Node| node.label() == Some(button);
    let mut buttons = nodes.iter().map(|(_, node)| node).filter(named);
    buttons
        .find_map(|node| node.keyboard_shortcut())
        .map(str::to_owned)
}

/// The name of what holds the keyboard.
fn held_by(output: &egui::FullOutput) -> Option<String> {
    let update = output.platform_output.accesskit_update.as_ref()?;
    let (_, node) = update.nodes.iter().find(|(id, _)| *id == update.focus)?;
    node.label().map(str::to_owned)
}

pub(super) fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        // egui derives repeat from the sequence of presses and releases.
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn shifted_punctuation_cannot_take_a_fine_turn_without_confirmation() {
    let mut window = Window::new();
    window.click("Turn left: ←");
    window.press(Key::Slash, Modifiers::NONE);
    let fine = |window: &Window| {
        window
            .keys()
            .asked(Key::Questionmark, Some(Key::Slash), Modifiers::SHIFT)
    };
    assert_eq!(fine(&window), Some((Action::TurnLeft, true)));
    window.click("Mute: M");
    for pressed in [true, false] {
        window.draw(vec![Event::Key {
            key: Key::Questionmark,
            physical_key: Some(Key::Slash),
            pressed,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        }]);
    }
    assert_eq!(window.label(Action::Mute).as_deref(), Some("M"));
    assert_eq!(fine(&window), Some((Action::TurnLeft, true)));
    window.click(&tr::shortcuts_take());
    assert_eq!(window.label(Action::TurnLeft), None);
    assert_eq!(fine(&window), Some((Action::Mute, false)));
    let saved = serde_json::to_string(&window.keys()).unwrap();
    assert_eq!(
        serde_json::from_str::<Shortcuts>(&saved).unwrap(),
        window.keys()
    );
    window.click("Turn left: Not set");
    window.press(Key::Slash, Modifiers::NONE);
    assert_eq!(window.label(Action::TurnLeft), None);
    assert_eq!(fine(&window), Some((Action::Mute, false)));
}

#[test]
fn recording_owns_a_held_key_until_release() {
    let mut window = Window::new();
    window.app.muted = true;
    let up = window.label(Action::VolumeUp).unwrap();
    window.click(&format!("Volume up: {up}"));
    for _ in 0..3 {
        window.draw(vec![key_event(Key::U, true)]);
        assert_eq!(window.label(Action::VolumeUp).as_deref(), Some("U"));
        assert!(window.app.muted);
        assert!((window.app.volume - 0.8).abs() < 1e-4);
    }
    assert!(window.answers(Key::J, Modifiers::NONE));
    window.draw(vec![key_event(Key::U, false), key_event(Key::U, true)]);
    assert!(!window.app.muted);
    assert!((window.app.volume - 0.85).abs() < 1e-4);
}

#[test]
#[cfg(macinrender_output)]
fn recenter_and_turn_in_one_pass_reach_the_tracker_in_order() {
    let mut window = Window::new();
    window.press(Key::ArrowRight, Modifiers::NONE);
    window.turned(-5.);
    for (first, second, yaw) in [(Key::R, Key::ArrowLeft, 5.), (Key::ArrowLeft, Key::R, 0.)] {
        window.draw(vec![
            key_event(first, true),
            key_event(first, false),
            key_event(second, true),
            key_event(second, false),
        ]);
        window.turned(yaw);
    }
}

#[test]
#[cfg(macinrender_output)]
fn an_open_volume_menu_keeps_the_listener_and_transport_keys() {
    let mut window = Window::new();
    window.click("Turn left: ←");
    window.press(Key::B, Modifiers::NONE);
    let output = window.draw(vec![]);
    window.click_at(middle(&output, &tr::transport_volume("80")));
    assert!(egui::Popup::is_any_open(&window.ctx));
    assert!(!window.ctx.egui_wants_keyboard_input());
    assert!(!window.answers(Key::B, Modifiers::NONE));
    assert!(!window.answers(Key::M, Modifiers::NONE));
    assert!(!window.app.muted);
    window.turned(0.);
    window.press(Key::Escape, Modifiers::NONE);
    assert!(window.answers(Key::B, Modifiers::NONE));
    window.turned(5.);
}

#[test]
#[cfg(macinrender_output)]
fn a_key_that_is_recorded_is_not_carried_out() {
    let mut window = Window::new();
    window.press(Key::ArrowLeft, Modifiers::NONE);
    window.turned(5.);
    window.click("Turn left: ←");
    window.press(Key::A, Modifiers::NONE);
    window.turned(5.);
    window.press(Key::A, Modifiers::NONE);
    window.turned(10.);
    window.press(Key::A, Modifiers::SHIFT);
    window.turned(11.);
    window.press(Key::ArrowLeft, Modifiers::NONE);
    window.turned(11.);
}

#[test]
fn edits_before_boot_survive_loading_and_preserve_recovered_bindings() {
    for recover in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let doc = serde_json::json!({
            "version": 3, "preferences": {
                "shortcuts": {"next-view": ["N"], "mute": ["U"]},
                "volume": 0.35
            }
        });
        std::fs::write(&settings, doc.to_string()).unwrap();
        if recover {
            std::fs::rename(&settings, settings.with_extension("json.bak")).unwrap();
            std::fs::write(&settings, b"{").unwrap();
        }
        let mut window = Window::before_boot(dir);
        window.draw(vec![]);
        window.draw(vec![]);
        window.click(if recover { "Mute: M" } else { "Mute: U" });
        window.press(Key::B, Modifiers::NONE);
        window.click("Play or pause: Space");
        window.press(Key::Backspace, Modifiers::NONE);
        assert!(!window.app.library.ready);
        assert_eq!(window.label(Action::Mute).as_deref(), Some("B"));
        let Window {
            mut app, ctx, dir, ..
        } = window;
        if recover {
            until(&mut app, &ctx, |app| {
                app.library.ready && !app.library.busy()
            });
            assert!(
                app.library
                    .error
                    .as_deref()
                    .is_some_and(|e| e.contains("loaded the previous preferences"))
            );
        } else {
            settle(&mut app, &ctx);
        }
        let keys = app.preferences.shortcuts;
        assert_eq!(keys.label(Action::Mute).as_deref(), Some("B"));
        assert_eq!(keys.label(Action::PlayPause).as_deref(), Some("K"));
        assert_eq!(keys.label(Action::NextView).as_deref(), Some("N"));
        assert!((app.volume - 0.35).abs() < 1e-4);
        // Check the regular debounced save before closing the app.
        *app.preferences_dirty_at.as_mut().unwrap() -= Duration::from_secs(1);
        app.persist_state(&ctx, false);
        app.library.shutdown();
        assert_eq!(crate::preferences::startup_controls(dir.path()).1, keys);
    }
}

#[test]
fn a_new_key_works_at_once_and_is_there_the_next_time() {
    let mut window = Window::new();
    assert!(window.answers(Key::J, Modifiers::NONE));
    assert!(!window.answers(Key::B, Modifiers::NONE));

    let output = window.click("Back 5 seconds: J");
    assert!(has(&output, "Back 5 seconds: Press a key"));
    assert!(says(&output, "Esc cancels, Backspace clears") || cfg!(target_os = "macos"));
    // The modifiers show up as soon as they are held.
    let output = window.draw(vec![Event::Key {
        key: Key::F20,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::ALT | Modifiers::COMMAND,
    }]);
    assert!(has(&output, "Back 5 seconds: Ctrl Alt …") || cfg!(target_os = "macos"));

    let output = window.press(Key::B, Modifiers::NONE);
    assert!(has(&output, "Back 5 seconds: B"));
    assert!(window.answers(Key::B, Modifiers::NONE));
    assert!(!window.answers(Key::B, Modifiers::SHIFT));
    assert!(!window.answers(Key::J, Modifiers::NONE));

    let Window {
        mut app, ctx, dir, ..
    } = window;
    app.persist_state(&ctx, true);
    app.library.shutdown();
    drop(app);
    let (mut reopened, ctx) = open(dir.path());
    settle(&mut reopened, &ctx);
    let keys = reopened.preferences.shortcuts;
    assert_eq!(keys.label(Action::Backward).as_deref(), Some("B"));
    assert_eq!(keys.changed(), 1);
}

#[test]
fn both_conflicts_fit_with_a_long_key_and_the_shifted_action_listed_first() {
    let mut window = Window::new();
    window.size.x = 1134.;
    let held = Modifiers::COMMAND | Modifiers::ALT;
    window.click("Back 5 seconds: J");
    window.press(Key::PageDown, held | Modifiers::SHIFT);
    window.click("Forward 5 seconds: L");
    window.press(Key::PageDown, held);
    window.click("Turn left: ←");
    let output = window.press(Key::PageDown, held);
    let key = window.label(Action::Forward).unwrap();
    let warning = tr::shortcuts_taken_pair("Forward 5 seconds", key, "Back 5 seconds");
    assert!(says(&output, &warning));
    check(&output, &window, "two long conflicts");
}

#[test]
fn moving_a_turn_key_names_both_bindings_before_removing_them() {
    let mut window = Window::new();
    window.size.x = 1134.;
    window.click("Next view: V");
    window.press(Key::M, Modifiers::SHIFT);
    let before = window.keys();
    window.click("Turn left: ←");
    let output = window.press(Key::M, Modifiers::NONE);
    assert_eq!(window.keys(), before);
    assert!(says(
        &output,
        &tr::shortcuts_taken_pair("Mute", "M", "Next view")
    ));
    check(&output, &window, "two conflicts");
    window.press(Key::Escape, Modifiers::NONE);
    assert_eq!(window.keys(), before);
    window.click("Turn left: ←");
    window.press(Key::M, Modifiers::NONE);
    window.click(&tr::shortcuts_take());
    assert_eq!(window.label(Action::TurnLeft).as_deref(), Some("M"));
    assert_eq!(window.label(Action::Mute), None);
    assert_eq!(window.label(Action::NextView), None);
}

#[test]
fn a_key_in_use_moves_only_when_asked_to() {
    let mut window = Window::new();
    window.click("Back 5 seconds: J");
    for (key, held, why) in [
        (Key::Enter, Modifiers::NONE, tr::shortcuts_reserved("Enter")),
        (
            Key::L,
            Modifiers::NONE,
            tr::shortcuts_taken("Forward 5 seconds", "L"),
        ),
    ] {
        let output = window.press(key, held);
        assert!(says(&output, &why), "{why}");
        assert!(has(&output, "Back 5 seconds: Press a key"));
        assert_eq!(window.keys(), Shortcuts::default());
    }
    // The clipboard's keys never arrive as such.
    let output = window.draw(vec![Event::Copy]);
    let copy = crate::shortcuts::command_label(Key::C);
    assert!(says(&output, &tr::shortcuts_reserved(copy)));
    window.press(Key::L, Modifiers::NONE);
    let output = window.click(&tr::shortcuts_take());
    assert_eq!(window.label(Action::Backward).as_deref(), Some("L"));
    assert_eq!(window.label(Action::Forward), None);
    assert!(has(&output, "Forward 5 seconds: Not set"));
    // The buttons go by what is true now.
    assert_eq!(key_of(&output, "Back 5 seconds").as_deref(), Some("L"));
    assert_eq!(key_of(&output, "Forward 5 seconds"), None);
    window.ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.;
        style.interaction.show_tooltips_only_when_still = false;
    });
    for (label, tip) in [
        ("Back 5 seconds", "Back 5 seconds (L)"),
        ("Forward 5 seconds", "Forward 5 seconds"),
    ] {
        window.draw(vec![Event::PointerMoved(middle(&output, label))]);
        // Above the bar, and below the page's own rows of that name.
        let bar = window.size.y - shell::BOTTOM_BAND - 60.;
        let shown = (0..5).any(|_| {
            let text = painted_text(&window.draw(vec![]));
            let mut low = text.iter().filter(|(_, place, _)| place.top() > bar);
            low.any(|(said, ..)| said == tip)
        });
        assert!(shown, "{tip}");
    }
    assert!(says(&output, "2 changed"));

    // The one left without a key can have the other's, and then nothing is
    // where it was but everything has a place.
    window.click("Forward 5 seconds: Not set");
    let output = window.press(Key::J, Modifiers::NONE);
    assert_eq!(key_of(&output, "Forward 5 seconds").as_deref(), Some("J"));
    // Going back to one's own key takes it from whatever has it by now.
    let row = |output: &egui::FullOutput| {
        let name = visible_label_in(output, "Back 5 seconds");
        name.center().y
    };
    let y = row(&output);
    let reset = painted_text(&output)
        .into_iter()
        .find(|(said, place, _)| *said == tr::common_reset() && (place.center().y - y).abs() < 3.)
        .expect("a way back beside the name");
    window.click_at(reset.1.center());
    assert_eq!(window.label(Action::Backward).as_deref(), Some("J"));
    assert_eq!(window.label(Action::Forward), None);
    window.click(&tr::shortcuts_reset_all());
    assert_eq!(window.keys(), Shortcuts::default());
}

/// Painted in the settings pane, not in the list of sections beside it.
fn visible_label_in(output: &egui::FullOutput, label: &str) -> egui::Rect {
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    painted_text(output)
        .into_iter()
        .find(|(said, place, _)| said == label && place.left() > left)
        .unwrap_or_else(|| panic!("missing {label}"))
        .1
}

#[test]
fn the_wait_can_be_given_up_in_every_way() {
    type Way = (&'static str, fn(&mut Window));
    let ways: [Way; 7] = [
        ("Escape", |w| {
            w.press(Key::Escape, Modifiers::NONE);
        }),
        ("a press on the same key", |w| {
            w.click("Back 5 seconds: Press a key");
        }),
        ("a press elsewhere", |w| {
            w.click_at(egui::pos2(700., 640.));
        }),
        ("another section", |w| {
            w.app.select_settings_section(SettingsSection::Language);
            w.draw(vec![]);
        }),
        ("another page", |w| {
            w.app.shell.page = shell::Page::Albums;
            w.draw(vec![]);
        }),
        ("a search", |w| {
            w.app.settings_query = "key".into();
            w.draw(vec![]);
        }),
        ("another window", |w| {
            w.focused = false;
            w.draw(vec![]);
            w.focused = true;
        }),
    ];
    for (name, give_up) in ways {
        let mut window = Window::new();
        window.click("Back 5 seconds: J");
        give_up(&mut window);
        // The keys do again what they always did, and no more than that.
        assert!(!window.answers(Key::B, Modifiers::NONE), "{name}");
        assert!(window.answers(Key::J, Modifiers::NONE), "{name}");
        assert_eq!(window.keys(), Shortcuts::default(), "{name}");
    }
    // A press on another key waits for that one instead.
    let mut window = Window::new();
    window.click("Back 5 seconds: J");
    let output = window.click("Forward 5 seconds: L");
    assert!(has(&output, "Back 5 seconds: J"));
    assert!(has(&output, "Forward 5 seconds: Press a key"));
    window.press(Key::Escape, Modifiers::NONE);

    window.click("Hold orientation: H");
    let output = window.press(Key::Backspace, Modifiers::NONE);
    assert_eq!(window.label(Action::Hold), None);
    assert!(has(&output, "Hold orientation: Not set"));
    // The second of two keys goes on its own.
    window.click("Play or pause: Space");
    window.press(Key::Delete, Modifiers::NONE);
    assert_eq!(window.label(Action::PlayPause).as_deref(), Some("K"));
}

#[test]
fn a_key_can_be_changed_without_a_mouse() {
    let mut window = Window::new();
    let mut output = window.draw(vec![]);
    for _ in 0..80 {
        if held_by(&output).as_deref() == Some("Turn left: ←") {
            break;
        }
        output = window.press(Key::Tab, Modifiers::NONE);
    }
    assert_eq!(held_by(&output).as_deref(), Some("Turn left: ←"));
    // Held down, the key that starts it does not count as an answer.
    window.draw(vec![key_event(Key::Enter, true)]);
    window.draw(vec![key_event(Key::Enter, true)]);
    window.draw(vec![key_event(Key::Enter, false)]);
    window.draw(vec![]);
    // The arrows and Tab move nothing while it waits.
    for key in [Key::ArrowRight, Key::Tab] {
        let output = window.press(key, Modifiers::NONE);
        assert_eq!(
            held_by(&output).as_deref(),
            Some("Turn left: Press a key"),
            "{key:?}"
        );
    }
    let output = window.press(Key::B, Modifiers::NONE);
    assert_eq!(held_by(&output).as_deref(), Some("Turn left: B"));
    // The box keeps focus but must release its navigation keys.
    let output = window.press(Key::Tab, Modifiers::NONE);
    assert_eq!(held_by(&output).as_deref(), Some("Turn right: →"));
    window.press(Key::Enter, Modifiers::NONE);
    window.press(Key::Escape, Modifiers::NONE);
    let output = window.press(Key::Tab, Modifiers::NONE);
    assert_eq!(held_by(&output).as_deref(), Some("Look up: ↑"));
}

/// The sound itself says how loud it is only while something plays, so the
/// button says it for a moment.
#[test]
fn the_volume_keys_repeat_and_show_their_number_on_the_button() {
    let mut window = Window::new();
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    let level = |output: &egui::FullOutput, text: &str| {
        let button = middle(output, &tr::transport_volume(text));
        let mut painted = painted_text(output).into_iter();
        painted.any(|(said, place, _)| said == text && place.contains(button))
    };
    assert!(near(window.app.volume, 0.8));
    let output = window.press(Key::ArrowUp, Modifiers::COMMAND);
    assert!(near(window.app.volume, 0.85) && window.answered);
    assert!(level(&output, "85"));
    // Held down, it goes on.
    for repeat in [false, true, true, true] {
        window.draw(vec![Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: Modifiers::COMMAND,
        }]);
    }
    assert!(near(window.app.volume, 1.), "{}", window.app.volume);
    let output = window.draw(vec![]);
    assert!(level(&output, "100"));
    window.time += 2.;
    let output = window.draw(vec![]);
    assert!(!level(&output, "100"), "the speaker is back");

    window.press(Key::M, Modifiers::NONE);
    assert!(window.app.muted && near(window.app.volume, 1.));
    let output = window.press(Key::ArrowDown, Modifiers::COMMAND);
    assert!(window.app.muted && near(window.app.volume, 0.95));
    assert!(!level(&output, "95"), "nothing of it can be heard");
    window.press(Key::M, Modifiers::NONE);
    assert!(!window.app.muted);
    // Whoever types an M wants an M.
    window.click_at(egui::pos2(1050., 28.));
    window.press(Key::M, Modifiers::NONE);
    assert!(!window.app.muted && !window.answered);
}

#[test]
fn the_view_key_goes_round_the_presets_on_the_stage_and_nowhere_else() {
    let mut window = Window::new();
    let before = window.app.camera;
    assert!(!window.answers(Key::V, Modifiers::NONE));
    assert_eq!(window.app.camera, before);

    window.app.shell.enter_stage();
    window.app.preferences.lyrics.style.mode = crate::lyrics::Mode::Off;
    // Without a scene there is nothing to look at from elsewhere.
    assert!(!window.answers(Key::V, Modifiers::NONE));
    window.app.scene_renderer_ready = true;
    let mut angles = Vec::new();
    for _ in 0..5 {
        assert!(window.answers(Key::V, Modifiers::NONE));
        let camera = window.app.camera.settled();
        angles.push((camera.is_listener(), camera.azimuth_degrees().round()));
    }
    let iso = before.azimuth_degrees().round();
    assert_eq!(
        angles,
        [
            (false, 0.),
            (false, 0.),
            (false, 90.),
            (true, 0.),
            (false, iso)
        ]
    );
    window.app.preferences.lyrics.style.mode = crate::lyrics::Mode::Page;
    let page = window.app.display_mode() == crate::lyrics::Mode::Page;
    assert_eq!(window.answers(Key::V, Modifiers::NONE), !page);
}

/// The playback bar is drawn before the page, so its menus have closed by the
/// time the page looks at the key.
#[test]
fn escape_closes_a_menu_of_the_playback_bar_and_nothing_else() {
    let mut window = Window::new();
    let close_menu = |window: &mut Window| {
        let output = window.draw(vec![]);
        window.click_at(middle(&output, &tr::transport_volume("80")));
        assert!(egui::Popup::is_any_open(&window.ctx));
        let output = window.press(Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&window.ctx));
        output
    };
    window.app.library.catalog = Arc::new(screens::sample_catalog());
    window.app.shell.open(shell::Page::Songs);
    window.draw(vec![]);
    let output = window.draw(vec![]);
    window.click_at(visible_label(&output, "Ambient Works 0").center());
    let path = "/m/Artist Ambient Works/Ambient Works/0.m4a";
    assert!(says(&close_menu(&mut window), path));
    assert!(!says(&window.press(Key::Escape, Modifiers::NONE), path));

    window.app.shell.open(shell::Page::Playlists);
    let list = window.app.library.desired_browse.unwrap();
    let file = window.dir.path().join("first.ac4");
    window.app.library.mutate(Mutation::Add(list, vec![file]));
    settle(&mut window.app, &window.ctx);
    let entry = window.app.library.browse.as_ref().unwrap().entries[0].id;
    window.app.browse.selected.insert(entry);
    close_menu(&mut window);
    assert!(window.app.browse.selected.contains(&entry));
    window.press(Key::Escape, Modifiers::NONE);
    assert!(window.app.browse.selected.is_empty());

    window.click(&tr::playlist_manage());
    let managing = |output: &egui::FullOutput| says(output, &tr::playlist_done());
    assert!(managing(&close_menu(&mut window)));
    assert!(!managing(&window.press(Key::Escape, Modifiers::NONE)));
}

/// The names, notes and keys of every state, in the widths the page has.
#[test]
fn every_state_of_the_page_fits() {
    let mut window = Window::new();
    let long = Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
    for lang in crate::i18n::Language::ALL {
        crate::i18n::with_language(lang, || {
            for width in [920., 1134., 1512.] {
                // As high as the whole page, so that no row is scrolled away.
                window.size = vec2(width, 1800.);
                window.app.preferences.shortcuts = Shortcuts::default();
                let none = tr::shortcuts_none();
                check(&window.draw(vec![]), &window, "usual");
                for (action, name) in Action::ALL.map(|action| (action, action.name())) {
                    let usual = window.label(action).unwrap_or_else(|| none.clone());
                    let output = window.click(&format!("{name}: {usual}"));
                    check(&output, &window, "waiting");
                    for (key, held) in [
                        (Key::Enter, long),
                        // Whichever of the two is not its own is taken.
                        (Key::J, Modifiers::NONE),
                        (Key::H, Modifiers::NONE),
                        // Refused only where Shift is the fine step.
                        (Key::PageDown, Modifiers::SHIFT),
                    ] {
                        if window.app.preferences.shortcuts != Shortcuts::default() {
                            break;
                        }
                        let output = window.press(key, held);
                        check(&output, &window, "refused");
                    }
                    window.press(Key::Escape, Modifiers::NONE);
                    window.app.preferences.shortcuts = Shortcuts::default();
                    // A key too long for its box, and none at all.
                    window.click(&format!("{name}: {usual}"));
                    let long = if action.turns() {
                        Modifiers::COMMAND | Modifiers::ALT
                    } else {
                        long
                    };
                    let output = window.press(Key::PageDown, long);
                    assert_ne!(window.keys(), Shortcuts::default());
                    if action != Action::PlayPause {
                        check(&output, &window, "long");
                    }
                    let label = window.label(action).unwrap();
                    window.click(&format!("{name}: {label}"));
                    let output = window.press(Key::Delete, Modifiers::NONE);
                    assert!(has(&output, &format!("{name}: {none}")));
                    check(&output, &window, "none");
                    window.app.preferences.shortcuts = Shortcuts::default();
                }
            }
        });
    }
}

/// Nothing in the pane is cut short, and every key ends where the controls of
/// the settings do.
fn check(output: &egui::FullOutput, window: &Window, state: &str) {
    let left = shell::RAIL_WIDTH + SIDEBAR_WIDTH;
    let pane = egui::Rect::from_min_max(
        egui::pos2(left, shell::TOP_BAND),
        window.size.to_pos2() - vec2(0., shell::BOTTOM_BAND),
    );
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape
            && pane.contains(text.visual_bounding_rect().center())
        {
            let words = &text.galley.job.text;
            assert!(!text.galley.elided, "{state}: {words} at {}", window.size.x);
        }
    }
    let middle = pane.center().x.round();
    let ends = if form::paired(pane) {
        vec![middle, pane.right()]
    } else {
        vec![pane.right()]
    };
    let slot = form::Cell::whole(pane).slot(0).width() + form::GAP;
    let boxes = crate::ui_kit::tests::boxes(output, pane, 30.);
    assert!(boxes.len() >= Action::ALL.len(), "{state}: {}", boxes.len());
    for area in boxes {
        assert!(
            ends.iter().any(|end| {
                let off = end - form::GAP - area.right();
                off.abs() < 0.6 || (off - slot).abs() < 0.6
            }),
            "{state}: {area:?} at {}",
            window.size.x
        );
    }
}
