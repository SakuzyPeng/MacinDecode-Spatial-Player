//! The keys that go to a page: which one, what the search field leaves to
//! them, and where they are named.
use super::shortcuts::{Window, key_event, key_of, middle, says};
use super::*;
use crate::shortcuts::{Action, Chord};
use egui::{Event, Key, Modifiers};

const PAGES: [(Key, Action, shell::Page); 8] = [
    (Key::Num1, Action::OpenAlbums, shell::Page::Albums),
    (Key::Num2, Action::OpenSongs, shell::Page::Songs),
    (Key::Num3, Action::OpenArtists, shell::Page::Artists),
    (Key::Num4, Action::OpenPlaylists, shell::Page::Playlists),
    (Key::Num5, Action::OpenSearch, shell::Page::Search),
    (Key::Num6, Action::OpenFavourites, shell::Page::Favourites),
    (Key::Num7, Action::OpenStage, shell::Page::Stage),
    (Key::Num8, Action::OpenSettings, shell::Page::Settings),
];

fn give(window: &mut Window, action: Action, key: Key, held: Modifiers) {
    let keys = &mut window.app.preferences.shortcuts;
    keys.assign(action, 0, Chord::from_event(key, None, held));
}

/// A window with a small library, where Command or Ctrl and a number go to
/// the page at that place of the rail.
fn numbered() -> Window {
    let mut window = Window::new();
    window.app.library.catalog = Arc::new(screens::sample_catalog());
    for (key, action, _) in PAGES {
        give(&mut window, action, key, Modifiers::COMMAND);
    }
    window
}

/// A key that types, as the system reports it: the text comes right after.
fn typed(key: Key, text: &str) -> Vec<Event> {
    vec![key_event(key, true), Event::Text(text.into())]
}

#[test]
fn a_key_goes_to_its_page_from_every_other_and_none_is_set_at_first() {
    let mut window = Window::new();
    for (key, action, _) in PAGES {
        assert_eq!(window.label(action), None);
        for held in [Modifiers::NONE, Modifiers::COMMAND] {
            assert!(!window.answers(key, held), "{key:?}");
        }
    }
    assert_eq!(window.app.shell.page, shell::Page::Settings);

    let mut window = numbered();
    let album = window.app.library.catalog.albums[0].key.clone();
    for (_, _, from) in PAGES {
        for (key, _, to) in PAGES {
            window.app.shell.open(from.clone());
            if from == to && to == shell::Page::Stage {
                continue;
            }
            window.draw(vec![]);
            assert!(window.answers(key, Modifiers::COMMAND));
            assert_eq!(window.app.shell.page, to, "from {from:?}");
        }
    }
    // Like the rail, a key leads out of the details and forgets them.
    window.app.shell.open(shell::Page::Songs);
    window.app.shell.push(shell::Page::Album(album));
    window.press(Key::Num1, Modifiers::COMMAND);
    assert_eq!(window.app.shell.page, shell::Page::Albums);
    assert!(!window.app.shell.can_go_back());
}

#[test]
fn the_key_of_the_stage_leads_back_from_it() {
    let mut window = numbered();
    let album = shell::Page::Album(window.app.library.catalog.albums[0].key.clone());
    window.app.shell.open(shell::Page::Albums);
    window.app.shell.push(album.clone());
    let down = |pressed| Event::Key {
        key: Key::Num7,
        physical_key: Some(Key::Num7),
        pressed,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    // Held down, it does not go back and forth.
    for _ in 0..4 {
        window.draw(vec![down(true)]);
        assert_eq!(window.app.shell.page, shell::Page::Stage);
    }
    window.draw(vec![down(false)]);
    window.draw(vec![down(true)]);
    assert_eq!(window.app.shell.page, album);
    assert!(window.app.shell.can_go_back());
    window.draw(vec![down(false)]);

    window.press(Key::Num7, Modifiers::COMMAND);
    window.press(Key::Num3, Modifiers::COMMAND);
    assert_eq!(window.app.shell.page, shell::Page::Artists);
}

#[test]
fn a_letter_that_opens_the_search_does_not_end_up_in_its_field() {
    let mut window = Window::new();
    // High enough for the whole page of the shortcuts.
    window.size.y = 1000.;
    window.click("Go to Search: Not set");
    window.press(Key::S, Modifiers::NONE);
    assert_eq!(window.label(Action::OpenSearch).as_deref(), Some("S"));
    assert_eq!(window.app.shell.page, shell::Page::Settings);

    // Held for long enough to repeat, with the field ready to be typed into.
    for _ in 0..4 {
        window.draw(typed(Key::S, "s"));
        assert_eq!(window.app.shell.page, shell::Page::Search);
    }
    assert!(window.ctx.text_edit_focused());
    let empty = tr::library_search_hint();
    assert!(says(&window.draw(vec![key_event(Key::S, false)]), &empty));
    // From then on it is a letter like any other.
    window.draw(typed(Key::S, "s"));
    let output = window.draw(vec![key_event(Key::S, false)]);
    assert!(says(&output, "s") && !says(&output, &empty));
}

#[test]
fn a_field_leaves_the_keys_that_mean_nothing_to_it() {
    let mut window = numbered();
    let search = |window: &mut Window| {
        window.app.shell.open(shell::Page::Search);
        window.draw(vec![]);
        window.draw(vec![]);
        assert!(window.ctx.text_edit_focused());
    };
    search(&mut window);
    assert!(window.answers(Key::Num2, Modifiers::COMMAND));
    assert_eq!(window.app.shell.page, shell::Page::Songs);
    give(&mut window, Action::OpenSongs, Key::F2, Modifiers::NONE);
    search(&mut window);
    assert!(window.answers(Key::F2, Modifiers::NONE));
    assert_eq!(window.app.shell.page, shell::Page::Songs);

    // It writes, moves its cursor and undoes with these.
    search(&mut window);
    assert!(!window.answers(Key::ArrowLeft, Modifiers::COMMAND));
    give(&mut window, Action::OpenAlbums, Key::Z, Modifiers::COMMAND);
    assert!(!window.answers(Key::Z, Modifiers::COMMAND));
    give(&mut window, Action::OpenSongs, Key::Num2, Modifiers::NONE);
    window.draw(typed(Key::Num2, "2"));
    let output = window.draw(vec![key_event(Key::Num2, false)]);
    assert!(says(&output, "2"));
    assert_eq!(window.app.shell.page, shell::Page::Search);
}

#[test]
fn escape_leaves_the_search_field_to_the_keys() {
    let mut window = numbered();
    give(&mut window, Action::OpenSongs, Key::Num2, Modifiers::NONE);
    give(&mut window, Action::OpenSearch, Key::Num5, Modifiers::NONE);
    window.app.shell.pages.set_query("night");
    window.app.shell.open(shell::Page::Search);
    window.draw(vec![]);
    let typing = |window: &Window| window.ctx.text_edit_focused();

    // Under a menu Escape closes that, and on a row it clears the selection.
    // The field still has the keyboard afterwards.
    let output = window.draw(vec![]);
    let codecs = visible_label(&output, &tr::library_all_codecs()).center();
    let volume = middle(&output, &tr::transport_volume("80"));
    for menu in [codecs, volume] {
        window.click_at(menu);
        assert!(egui::Popup::is_any_open(&window.ctx));
        window.press(Key::Escape, Modifiers::NONE);
        assert!(!egui::Popup::is_any_open(&window.ctx) && typing(&window));
    }
    let output = window.draw(vec![]);
    let path = "/m/白鲸电台/长夜电波/4.m4a";
    let output = window.click_at(visible_label(&output, "Night Drive").center());
    assert!(says(&output, path) && !typing(&window));
    let output = window.press(Key::Escape, Modifiers::NONE);
    assert!(!says(&output, path) && typing(&window));

    window.press(Key::Escape, Modifiers::NONE);
    window.draw(vec![]);
    assert!(!typing(&window));
    // Its own key and a click ask for it again.
    window.draw(typed(Key::Num5, "5"));
    let output = window.draw(vec![key_event(Key::Num5, false)]);
    assert!(typing(&window) && says(&output, "night"));
    window.press(Key::Escape, Modifiers::NONE);
    assert!(!typing(&window));
    window.click_at(visible_label(&output, "night").center());
    assert!(typing(&window));

    window.press(Key::Escape, Modifiers::NONE);
    window.draw(typed(Key::Num2, "2"));
    assert_eq!(window.app.shell.page, shell::Page::Songs);
    // Whoever comes back wants to type again.
    window.app.shell.open(shell::Page::Search);
    window.draw(vec![]);
    let output = window.draw(vec![]);
    assert!(typing(&window) && says(&output, "night"));
}

#[test]
fn the_rail_and_the_way_back_name_their_keys() {
    let mut window = numbered();
    window.ctx.all_styles_mut(|style| {
        style.interaction.tooltip_delay = 0.;
        style.interaction.show_tooltips_only_when_still = false;
    });
    let tip = |window: &mut Window, control: &str, text: &str| {
        let output = window.draw(vec![]);
        window.draw(vec![Event::PointerMoved(middle(&output, control))]);
        (0..5).find_map(|_| {
            let mut painted = painted_text(&window.draw(vec![])).into_iter();
            painted.find(|(said, ..)| said == text)
        })
    };
    window.app.shell.open(shell::Page::Albums);
    let output = window.draw(vec![]);
    let key = window.label(Action::OpenSongs).unwrap();
    assert_eq!(key_of(&output, "Songs"), Some(key.clone()));
    let (_, place, _) = tip(&mut window, "Songs", &format!("Songs ({key})")).unwrap();
    // On a level with its cell, and none of the rail is behind it.
    let cell = middle(&output, "Songs");
    assert!(place.left() > shell::RAIL_WIDTH && (place.center().y - cell.y).abs() < 3.);
    // Without a key there is nothing to add to the name.
    window.app.preferences.shortcuts.reset(Action::OpenSongs);
    let output = window.draw(vec![]);
    assert_eq!(key_of(&output, "Songs"), None);
    let names = |output: &egui::FullOutput| {
        let text = painted_text(output);
        text.iter().filter(|(said, ..)| said == "Songs").count()
    };
    let before = names(&output);
    window.draw(vec![Event::PointerMoved(middle(&output, "Songs"))]);
    assert!((0..5).all(|_| names(&window.draw(vec![])) == before));

    window.app.shell.enter_stage();
    let back = tr::shell_back_to_library();
    let key = window.label(Action::OpenStage).unwrap();
    let output = window.draw(vec![]);
    assert_eq!(key_of(&output, &back), Some(key.clone()));
    assert!(tip(&mut window, &back, &format!("{back} ({key})")).is_some());
}

#[test]
fn stage_key_released_in_the_same_pass_can_be_pressed_again() {
    let mut w = Window::new();
    give(&mut w, Action::OpenStage, Key::S, Modifiers::NONE);
    let both = || {
        vec![
            key_event(Key::S, true),
            Event::Text("s".into()),
            key_event(Key::S, false),
        ]
    };
    w.draw(both());
    w.draw(vec![]);
    assert_eq!(w.app.shell.page, shell::Page::Stage);
    w.draw(both());
    w.draw(vec![]);
    assert_eq!(w.app.shell.page, shell::Page::Settings);
}
