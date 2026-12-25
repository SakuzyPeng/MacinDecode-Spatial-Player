//! Objects on the room's virtual speakers: the settings page and the stage.
use super::*;
use crate::app::settings_window::SIDEBAR_WIDTH;
use crate::backend::{BinauralRenderer, ObjectInput, SpatialBackendKind, SpeakerLayout};
use crate::scene_view::{ObjectView, SceneViewMirror};

fn in_a_room(app: &mut PlayerApp, objects: ObjectInput) {
    let mut settings = app.output.settings().clone();
    settings.null_output = true;
    settings.mode = SpatialBackendKind::SafBinaural;
    settings.binaural_renderer = BinauralRenderer::Room;
    settings.room_objects = objects;
    app.output.install_settings(settings);
}

#[test]
fn objects_can_go_through_virtual_speakers_and_the_page_says_what_follows() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    in_a_room(&mut app, ObjectInput::Direct);
    app.shell.page = shell::Page::Settings;
    app.settings_section = SettingsSection::Room;
    let mut time = 0.;
    let mut draw = |app: &mut PlayerApp, events: Vec<egui::Event>| {
        time += 0.1;
        ui_frame(app, &ctx, time, events)
    };
    let said = |output: &egui::FullOutput, text: &str| {
        let mut texts = painted_text(output).into_iter();
        texts.any(|(painted, ..)| painted == text)
    };
    let _ = draw(&mut app, vec![]);
    let page = draw(&mut app, vec![]);
    // The layout is only named, and the scale of the scene is a choice.
    assert!(said(&page, &tr::room_array_unused()) && said(&page, "7.1.4"));
    assert!(!said(&page, "9.1.6") && said(&page, &tr::room_scale_fixed()));
    let choice = painted_text(&page)
        .into_iter()
        .filter(|(text, rect, _)| {
            *text == tr::room_objects_speakers() && rect.left() > SIDEBAR_WIDTH + 200.
        })
        .min_by(|(_, a, _), (_, b, _)| a.top().total_cmp(&b.top()))
        .unwrap()
        .1
        .center();
    let click =
        |app: &mut PlayerApp,
         at,
         draw: &mut dyn FnMut(&mut PlayerApp, Vec<egui::Event>) -> egui::FullOutput| {
            for pressed in [true, false] {
                draw(
                    app,
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            draw(app, vec![])
        };
    let page = click(&mut app, choice, &mut draw);
    assert_eq!(app.output.settings().room_objects, ObjectInput::Speakers);
    // Now it is the other way round.
    assert!(said(&page, &tr::room_stage_objects()) && !said(&page, &tr::room_scale_fixed()));
    assert!(said(&page, &tr::room_array_note()));
    let page = click(&mut app, visible_label(&page, "9.1.6").center(), &mut draw);
    assert_eq!(
        app.output.settings().room_speakers,
        SpeakerLayout::NineOneSix
    );
    assert_eq!(app.output.settings().layout, SpeakerLayout::SevenOneFour);
    assert!(said(&page, &tr::room_array_detail("9.1.6")));
    // The stage before the room, on the way to the headphones.
    app.settings_section = SettingsSection::Output;
    let _ = draw(&mut app, vec![]);
    let page = draw(&mut app, vec![]);
    let step = visible_label(&page, &tr::room_array_step("9.1.6"));
    let room = painted_text(&page)
        .into_iter()
        .filter(|(text, rect, _)| {
            *text == tr::engine_room() && (rect.center().y - step.center().y).abs() < 2.
        })
        .map(|(_, rect, _)| rect.left());
    assert!(room.into_iter().any(|left| left > step.right()));
    let _ = click(&mut app, step.center(), &mut draw);
    assert_eq!(app.settings_section, SettingsSection::Room);
}

/// One element that has sounded at this level for the whole of a meter's window.
fn sounding(mirror: &SceneViewMirror, app: &PlayerApp, name: Option<&'static str>, level: f32) {
    let energy = measured_lfe(level, 480).energy;
    for bin in 0..40 {
        let element = ObjectView {
            element_id: 1,
            channel_label: name,
            active: true,
            gain: 1.0,
            position: [0.0, 0.0, -1.0],
            energy,
            ..Default::default()
        };
        mirror.write(app.decoder.playback_key(), [element], bin * 480, 48_000);
    }
}

#[test]
fn the_stage_shows_the_speakers_or_the_objects_that_are_mixed_to_them() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    let show = |app: &mut PlayerApp| {
        let frame = app.read_stage().unwrap();
        // Attack and release only follow from here on.
        std::thread::sleep(Duration::from_millis(30));
        let _ = app.read_stage();
        let (_, peak, _) = app.object_meters.bank_row(0, app.meter_readout);
        (frame.objects()[0].channel_label, peak)
    };
    in_a_room(&mut app, ObjectInput::Direct);
    assert!(app.output.speaker_view().is_none());
    sounding(app.output.scene_view(), &app, None, 0.5);
    let (name, peak) = show(&mut app);
    assert_eq!(name, None);
    assert!(peak > 0.05, "{peak}");
    // The speaker is much quieter, and its meter knows nothing of the object.
    in_a_room(&mut app, ObjectInput::Speakers);
    sounding(app.output.speaker_view().unwrap(), &app, Some("L"), 0.001);
    let (name, peak) = show(&mut app);
    assert_eq!(name, Some("L"));
    assert!(peak < 0.005, "{peak}");
    app.preferences.speakers_on_stage = false;
    let (name, peak) = show(&mut app);
    assert_eq!(name, None);
    assert!(peak > 0.05, "{peak}");
}

#[test]
fn the_stage_menu_offers_the_speakers_while_they_play() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, ctx) = open(dir.path());
    crate::theme::install(&ctx);
    settle(&mut app, &ctx);
    app.shell.page = shell::Page::Stage;
    app.scene_renderer_ready = true;
    let offered = |menu: &egui::FullOutput| {
        let mut texts = painted_text(menu).into_iter();
        texts.any(|(text, ..)| text == tr::room_stage_menu())
    };
    in_a_room(&mut app, ObjectInput::Direct);
    assert!(!offered(&stage_options(&mut app, &ctx, 0.0)));
    // A press beside it closes the menu.
    click_widget(&mut app, &ctx, egui::pos2(700.0, 600.0), 1.0);
    in_a_room(&mut app, ObjectInput::Speakers);
    let menu = stage_options(&mut app, &ctx, 2.0);
    assert!(app.speakers_on_stage() && offered(&menu));
    let choice = visible_label(&menu, &tr::room_stage_menu()).center();
    click_widget(&mut app, &ctx, choice, 3.0);
    assert!(!app.speakers_on_stage());
}
