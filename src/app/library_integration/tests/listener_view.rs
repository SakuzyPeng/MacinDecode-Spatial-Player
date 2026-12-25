//! The stage out of the listener's own head: who turns when it is dragged, how
//! it is entered and left, and what is said about the part behind.
use super::*;
use crate::backend::SpatialBackendKind;
use crate::head_tracking::HeadSource;
use crate::scene_view::{ObjectView, SceneViewFrame, SceneViewMirror};
use crate::scene3d::camera::{Preset, ProjectionMode};
use egui::{Event, Modifiers, PointerButton, pos2, vec2};

const SIZE: egui::Vec2 = egui::vec2(1180., 760.);
/// Somewhere on the stage with nothing drawn over it.
const STAGE: egui::Pos2 = egui::pos2(700., 420.);

struct Stage {
    app: PlayerApp,
    ctx: egui::Context,
    time: f64,
    frame: Option<SceneViewFrame>,
    _dir: tempfile::TempDir,
}

impl Stage {
    fn new(mode: SpatialBackendKind, source: HeadSource) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, ctx) = open(dir.path());
        crate::theme::install(&ctx);
        settle(&mut app, &ctx);
        app.shell.enter_stage();
        app.scene_renderer_ready = true;
        app.preferences.lyrics.style.mode = crate::lyrics::Mode::Off;
        let mut settings = app.output.settings().clone();
        settings.mode = mode;
        settings.null_output = true;
        settings.head_source = source;
        app.output.install_settings(settings);
        let mut stage = Self {
            app,
            ctx,
            time: 0.,
            frame: None,
            _dir: dir,
        };
        stage.draw(vec![]);
        stage.draw(vec![]);
        stage
    }

    fn draw(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.02;
        let Self {
            app,
            ctx,
            time,
            frame,
            ..
        } = self;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                time: Some(*time),
                events,
                focused: true,
                ..Default::default()
            },
            |ui| {
                app.read_keys(ui.ctx());
                app.draw_stage_column(ui, frame.as_ref());
                app.draw_scene(ui, frame.as_ref(), None);
            },
        );
        output.textures_delta.clear();
        output
    }

    fn press(&mut self, pos: egui::Pos2, pressed: bool) -> egui::FullOutput {
        self.draw(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ])
    }

    fn click(&mut self, pos: egui::Pos2) -> egui::FullOutput {
        self.press(pos, true);
        self.press(pos, false)
    }

    fn click_label(&mut self, label: &str) {
        let frame = self.draw(vec![]);
        let pos = visible_label(&frame, label).center();
        self.click(pos);
        // Past the time in which one more press makes a double click.
        self.time += 1.;
        self.draw(vec![]);
    }

    /// In the listener's head, with the way there behind it.
    fn enter(&mut self) {
        self.app.camera.apply_preset(Preset::Listener, 1.4);
        self.app.camera.advance(5.);
        self.draw(vec![]);
    }

    fn drag(&mut self, by: egui::Vec2) {
        self.press(STAGE, true);
        for step in 1..=4_u8 {
            self.draw(vec![Event::PointerMoved(STAGE + by * f32::from(step) / 4.)]);
        }
    }

    fn look(&self) -> [f32; 2] {
        let camera = &self.app.camera;
        [camera.azimuth_degrees(), camera.elevation_degrees()]
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "{what}: {:?}", self.look());
            std::thread::sleep(Duration::from_millis(8));
            self.draw(vec![]);
        }
    }

    /// The pose the renderer is given.
    fn heard(&self) -> [f32; 3] {
        self.app.output.head_snapshot().pose.euler()
    }

    /// Objects sounding at full level, each in the room or locked to the head.
    fn show(&mut self, objects: &[([f32; 3], bool)]) {
        use crate::decoder::ContentHeadTracking::{HeadRelative, SceneRelative};
        self.app.object_loudness_visible = true;
        let key = self.app.decoder.playback_key();
        let mirror = SceneViewMirror::new();
        let bin = crate::scene_view::loudness_bin_frames(48_000);
        for tick in 0..8 {
            mirror.write(
                key,
                objects
                    .iter()
                    .zip(1..)
                    .map(|(&(position, locked), id)| ObjectView {
                        element_id: id,
                        active: true,
                        gain: 1.,
                        position,
                        tracking: if locked { HeadRelative } else { SceneRelative },
                        energy: crate::scene_view::ObjectEnergy {
                            sum_squares: f64::from(bin),
                            frames: bin,
                            peak: 1.,
                        },
                        ..Default::default()
                    }),
                tick * i64::from(bin),
                48_000,
            );
        }
        self.frame = mirror.read(key);
        let start = Instant::now();
        for step in 0..3 {
            self.app.object_meters.advance(
                self.frame.as_ref().unwrap(),
                key,
                48_000,
                start + Duration::from_secs(step),
            );
        }
    }
}

/// The middle of each loudness plate, which reads in tenths of a decibel.
fn plates(output: &egui::FullOutput) -> Vec<egui::Pos2> {
    painted_text(output)
        .iter()
        .filter(|(text, ..)| text.contains('.') && text.parse::<f32>().is_ok())
        .map(|(_, rect, _)| rect.center())
        .collect()
}

fn near(a: [f32; 2], b: [f32; 2], within: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < within)
}

/// Whoever looks down sees themselves, in the skin they chose. Level, there is
/// nothing of them in the picture.
#[test]
fn looking_down_shows_the_listeners_own_body() {
    use crate::scene3d::{figure, skin};

    let mut stage = Stage::new(SpatialBackendKind::SafBinaural, HeadSource::Automatic);
    stage.enter();
    let level = stage.app.scene_mesh.solid.len();
    // The scene follows the pointer: carried up, it shows the floor.
    stage.drag(vec2(0., -390.));
    assert!(stage.look()[1] < -60., "{:?}", stage.look());
    let body = stage.app.scene_mesh.solid.len() - level;
    assert_eq!(body, figure::BODY_PART_COUNT * 36);
    let in_view = |stage: &Stage| {
        let camera = stage.app.camera;
        let aspect = stage.app.scene_aspect;
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(aspect, 1.));
        stage.app.scene_mesh.solid.iter().any(|v| {
            camera.faces(v.position, aspect) && rect.contains(camera.project(v.position, rect))
        })
    };
    assert!(in_view(&stage));

    let image = image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 90, 160, 255]));
    let image = skin::tests::png(&image);
    stage.app.skins.active = Some(skin::Skin::decode(&image).unwrap());
    stage.draw(vec![]);
    assert!(stage.app.scene_mesh.solid.len() - level > 2 * body);
    assert!(in_view(&stage));
    stage.app.skins.active = None;
    // Back up to the level view, it is as it was.
    stage.draw(vec![Event::PointerMoved(STAGE)]);
    assert_eq!(stage.app.scene_mesh.solid.len(), level);
}

#[test]
#[cfg(macinrender_output)]
fn dragging_the_picture_turns_the_listener_and_the_sound_with_them() {
    let mut stage = Stage::new(SpatialBackendKind::SafBinaural, HeadSource::Automatic);
    stage.enter();
    assert!(near(stage.look(), [0., 0.], 0.01));

    // The scene follows the pointer: to the right shows what is on the left.
    stage.drag(vec2(180., 60.));
    let [yaw, pitch] = stage.look();
    assert!((20.0..40.0).contains(&yaw), "{yaw}");
    assert!((5.0..15.0).contains(&pitch), "{pitch}");
    assert_eq!(stage.app.output.settings().head_source, HeadSource::Manual);
    stage.until("the renderer's pose", |stage| {
        let [yaw, pitch, _] = stage.heard();
        near([yaw, pitch], stage.look(), 0.2)
    });

    // It stays there, as with the puck, and a key goes on from it.
    stage.press(STAGE + vec2(180., 60.), false);
    std::thread::sleep(Duration::from_millis(200));
    stage.draw(vec![]);
    assert!(near(stage.look(), [yaw, pitch], 0.3), "{:?}", stage.look());
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    stage.draw(vec![key(egui::Key::ArrowLeft)]);
    stage.until("a key's step", |stage| stage.look()[0] > yaw + 4.);

    // A double press on the scene faces front again.
    stage.time += 1.;
    stage.click(STAGE);
    stage.click(STAGE);
    stage.until("the front", |stage| near(stage.look(), [0., 0.], 0.05));
    assert!(
        stage
            .app
            .preferences
            .manual_head
            .iter()
            .all(|v| v.abs() < 1e-6)
    );
}

/// Where the head is not this program's to turn, a drag looks aside for as
/// long as it lasts.
fn glances_aside(mode: SpatialBackendKind, source: HeadSource) {
    let mut stage = Stage::new(mode, source);
    stage.enter();
    stage.drag(vec2(-240., 0.));
    assert!(stage.look()[0] < -25., "{:?}", stage.look());
    assert_eq!(stage.app.output.settings().head_source, source);
    assert!(stage.heard().iter().all(|angle| angle.abs() < 0.01));

    stage.press(STAGE - vec2(240., 0.), false);
    stage.until("the way back", |stage| near(stage.look(), [0., 0.], 1e-4));
    assert_eq!(stage.app.output.settings().head_source, source);
}

/// The system places the listener, or in this build nothing does.
#[test]
#[cfg(not(windows_spatial_output))]
fn a_drag_only_glances_aside_where_the_system_holds_the_head() {
    glances_aside(SpatialBackendKind::Automatic, HeadSource::Automatic);
}

/// A sensor turns the real head, in front of a screen that stays put.
#[test]
#[cfg(macinrender_output)]
fn a_drag_only_glances_aside_where_a_sensor_turns_the_head() {
    glances_aside(SpatialBackendKind::SafBinaural, HeadSource::Osc);
}

#[test]
fn the_view_is_entered_and_left_from_the_toolbar() {
    let mut stage = Stage::new(SpatialBackendKind::Automatic, HeadSource::Automatic);
    stage.app.camera.toggle_projection();
    stage.app.camera.toggle_projection();
    let outside = stage.app.camera;
    stage.click_label(&tr::camera_listener());
    assert!(stage.app.camera.is_listener());
    stage.until("the way in", |stage| stage.app.camera.entered() >= 1.);

    // There is no orthographic view from inside, so the pair waits.
    let frame = stage.draw(vec![]);
    let named = |name: &str| {
        painted_text(&frame)
            .into_iter()
            .find(|(text, ..)| text == name)
    };
    if let Some((_, orthographic, _)) = named(ProjectionMode::Perspective.label()) {
        stage.click(orthographic.center());
        assert_eq!(
            stage.app.camera.projection_mode(),
            ProjectionMode::Orthographic
        );
    }
    assert!(stage.app.camera.is_listener());
    // Nor is there anybody to see sitting down.
    let seat = visible_label(&frame, &tr::scene_sit_down()).center();
    stage.click(seat);
    assert!(!stage.app.listener_seated);

    stage.time += 1.;
    stage.click_label(&tr::camera_iso());
    assert!(!stage.app.camera.is_listener());
    stage.until("the way out", |stage| stage.app.camera.entered() <= 0.);
    assert!(near(
        stage.look(),
        [outside.azimuth_degrees(), outside.elevation_degrees()],
        1e-3
    ));
    assert_eq!(
        stage.app.camera.projection_mode(),
        ProjectionMode::Orthographic
    );
}

#[test]
#[cfg(macinrender_output)]
fn pressing_the_open_view_again_faces_the_front() {
    let mut stage = Stage::new(SpatialBackendKind::SafBinaural, HeadSource::Manual);
    stage.app.output.manual_head([70., 0., 0.]);
    stage.enter();
    stage.until("the listener's heading", |stage| {
        near(stage.look(), [70., 0.], 0.1)
    });
    stage.app.camera.zoom(200.);
    stage.click_label(&tr::camera_listener());
    stage.until("the front", |stage| near(stage.look(), [0., 0.], 0.05));
    assert!(stage.app.camera.is_listener());
    assert!((stage.app.camera.listener_field_degrees() - 90.).abs() < 0.01);
}

#[test]
fn only_what_is_ahead_is_named_and_the_plan_holds_the_rest() {
    let mut stage = Stage::new(SpatialBackendKind::Automatic, HeadSource::Automatic);
    // Ahead, to the left, behind.
    stage.show(&[[0., 0., -0.9], [-0.9, 0., 0.], [0.1, 0., 0.9]].map(|at| (at, false)));
    let named = |output: &egui::FullOutput| plates(output).len();
    let squares = |output: &egui::FullOutput, corner: egui::Rect, colour| {
        output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect)
                    if rect.fill == colour && rect.rect.width() < 8.
                        && corner.contains(rect.rect.center()))
            })
            .count()
    };
    let corner = egui::Rect::from_min_max(pos2(1040., 620.), pos2(1170., 750.));

    let outside = stage.draw(vec![]);
    assert_eq!(named(&outside), 3, "{:?}", painted_text(&outside));
    assert_eq!(squares(&outside, corner, crate::theme::INK), 0, "no plan");

    stage.enter();
    let inside = stage.draw(vec![]);
    assert_eq!(named(&inside), 1, "a plate for something beside or behind");
    assert_eq!(squares(&inside, corner, crate::theme::INK), 1);
    assert_eq!(squares(&inside, corner, crate::theme::ACCENT), 1);
    assert_eq!(squares(&inside, corner, crate::theme::MUTED), 2);
}

/// From inside, the floor and the footprints on it run under that corner.
#[test]
fn the_readout_has_its_corner_to_itself_in_the_listeners_view() {
    let mut stage = Stage::new(SpatialBackendKind::Automatic, HeadSource::Automatic);
    let cleared = |stage: &mut Stage| {
        let frame = stage.draw(vec![]);
        let (_, text, _) = painted_text(&frame)
            .into_iter()
            .find(|(text, ..)| text.contains("az "))
            .expect("the readout");
        let ground = |shape: &egui::Shape| {
            matches!(shape, egui::Shape::Rect(rect)
                if rect.fill == crate::theme::STAGE
                    && rect.rect.width() < text.width() + 20.
                    && rect.rect.expand(1.).contains_rect(text))
        };
        frame.shapes.iter().any(|shape| ground(&shape.shape))
    };
    assert!(!cleared(&mut stage), "outside nothing is under it");
    stage.enter();
    assert!(cleared(&mut stage));
}

/// What is locked to the head is heard in one place however it turns, so in
/// the view that turns with it it stays in one place too. The rest goes by.
#[test]
#[cfg(macinrender_output)]
fn what_is_locked_to_the_head_stays_in_the_picture_while_the_room_goes_by() {
    let mut stage = Stage::new(SpatialBackendKind::SafBinaural, HeadSource::Manual);
    stage.enter();
    stage.show(&[([0.3, 0., -0.8], true)]);
    let before = plates(&stage.draw(vec![]))[0];
    stage.show(&[([0.3, 0., -0.8], false)]);
    let fixed = plates(&stage.draw(vec![]))[0];
    assert!(before.distance(fixed) < 0.5, "they start in one place");

    stage.show(&[([0.3, 0., -0.8], true)]);
    stage.press(STAGE, true);
    for step in 1..=6_u8 {
        let to = STAGE + vec2(20., -4.) * f32::from(step);
        let frame = stage.draw(vec![Event::PointerMoved(to)]);
        let now = plates(&frame)[0];
        // The plate floats above its object by the room's up, not the head's.
        assert!(now.distance(before) < 3., "{step}: {before:?} to {now:?}");
    }
    stage.show(&[([0.3, 0., -0.8], false)]);
    let gone = plates(&stage.draw(vec![]))[0];
    assert!(gone.x > fixed.x + 60., "{fixed:?} to {gone:?}");
}
