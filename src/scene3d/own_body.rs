//! What the listener sees of themselves, looking out of their own head.
//!
//! The figure everyone else sees is gone by the time the eye has come in
//! through the back of its head. Its owner still has a body, in the skin they
//! chose and in the chair they sit in, and sees it on looking down. A level
//! view stays clear: the scene is what there is to see, and [`opacity`] keeps
//! the body out of it. How the body is held for its owner is
//! [`Stance::seen_from_within`].
use super::{
    figure::{Figure, Stance},
    mesh::{BodyFade, MeshBuilder, ViewContext, dot},
    params,
    scene::{SceneInput, add_figure_part, add_seat, floor_of},
    switch::Stages,
};

/// How much of the body is there to see.
pub(super) fn opacity(stance: Stance, view: &ViewContext) -> f32 {
    let Some(eye) = view.eye else {
        return 0.0;
    };
    let arrived = 1.0 - eye.away([0.0; 3]) / params::LISTENER_BODY_REACH;
    // While switching rooms the head can move. Flying in from a panned
    // view can also take the eye through the torso even with the head still
    // at the origin. Reserve the same clearance used by Listener::near.
    let drop = (-eye.position[1] / stance.unit).max(0.0);
    let below = params::LISTENER_HEAD_LEEWAY - stance.head_away() - drop;
    let [x, y, z] = eye.axes[2];
    let share = |angle: f32, [from, to]: [f32; 2]| (angle.to_degrees() - from) / (to - from);
    let down = share(y.asin(), params::LISTENER_BODY_PITCH_DEGREES);
    // The body faces the front, whichever way the head is turned.
    let turned = share(x.atan2(z).abs(), params::LISTENER_BODY_TURN_DEGREES);
    [arrived, below, down, 1.0 - turned]
        .into_iter()
        .fold(1.0, f32::min)
        .max(0.0)
}

/// Keep the skin's normal depth and clothing alpha. Fading individual faces
/// would let a nearly invisible sleeve win the depth test over the arm and
/// over any fading sound source behind it.
pub(super) fn add(
    mesh: &mut MeshBuilder,
    input: SceneInput<'_>,
    stance: Stance,
    stages: Stages,
    view: &ViewContext,
) {
    let opacity = opacity(stance, view);
    if opacity <= 0.0 {
        return;
    }
    debug_assert!(mesh.solid.is_empty() && mesh.transparent.is_empty());
    draw(mesh, input, stance, stages, view);
    // A shallow nod often leaves the entire body below the picture.
    // One separating plane suffices to skip the upload and any extra render.
    let eye = view.eye.expect("a body is visible only from inside");
    let mut vertices = mesh.solid.iter().chain(mesh.transparent.iter().flatten());
    if vertices.all(|v| dot(eye.from(v.position), eye.axes[1]) > eye.slope * eye.depth(v.position))
    {
        mesh.solid.clear();
        mesh.transparent.clear();
    } else if opacity < 1.0 {
        mesh.body_fade = Some(BodyFade {
            solid_vertices: mesh.solid.len(),
            opacity,
        });
    }
}

/// The body, and what its owner can see of the chair.
fn draw(
    mesh: &mut MeshBuilder,
    input: SceneInput<'_>,
    stance: Stance,
    stages: Stages,
    view: &ViewContext,
) {
    let body = stance.seen_from_within();
    if let Some(skin) = input.skin {
        skin.draw_body(mesh, body, view);
    } else {
        for part in Figure::body_in(body) {
            add_figure_part(mesh, part, view);
        }
    }
    if stages.seat > 0.0 {
        let floor = floor_of(input.room);
        let seat = Stance::seated(stance.unit).seat_from_within(floor);
        add_seat(mesh, seat, stages.seat, floor, view);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        camera::{Camera, Preset},
        listener::Eye,
        room::RoomView,
        scene::{figure_opacity, stance_of},
        skin::{Skin, tests::png},
        switch::InRoom,
    };
    use super::*;
    use crate::{room_package, theme};
    use eframe::egui::{Vec2, vec2};

    /// Out of the listener's head, as [`Camera::look`] and the wheel leave it.
    fn inside(pose: [f32; 3], wheel: f32, aspect: f32) -> Camera {
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Listener, aspect);
        camera.advance(10.0);
        camera.look(pose);
        camera.zoom(wheel);
        camera
    }

    fn view(camera: &Camera, size: Vec2) -> ViewContext {
        ViewContext::new(camera, size, theme::INK, theme::STAGE)
    }

    fn seen(stance: Stance, pose: [f32; 3]) -> f32 {
        opacity(stance, &view(&inside(pose, 0.0, 1.4), vec2(840., 600.)))
    }

    /// A room of these dimensions, heard from its middle.
    fn room(dimensions: [f64; 3]) -> RoomView {
        let mut room = room_package::RoomGeometry::parse(room_package::BUILTIN_MANIFEST).unwrap();
        room.dimensions = dimensions;
        room.listener = [dimensions[0] / 2.0, dimensions[1] / 2.0, 1.2];
        RoomView::new(&room, None)
    }

    fn standing() -> Stance {
        Stance::standing(params::ROOM_FLOOR_Y)
    }

    /// Every point of the body and the chair.
    fn points(input: SceneInput<'_>, stages: Stages) -> Vec<[f32; 3]> {
        let mut mesh = MeshBuilder::default();
        let view = view(&inside([0.0, -60.0, 0.0], 0.0, 1.4), vec2(840., 600.));
        let stance = stance_of(input.room, stages);
        draw(&mut mesh, input, stance, stages, &view);
        let solid = mesh.solid.iter().chain(mesh.transparent.iter().flatten());
        solid.map(|vertex| vertex.position).collect()
    }

    #[test]
    fn a_level_view_stays_clear_whichever_way_it_goes() {
        for stance in [standing(), Stance::seated(0.01)] {
            for turn in -12..=12_i8 {
                for pitch in [-10.0, 0.0, 35.0, 85.0] {
                    let pose = [f32::from(turn) * 15.0, pitch, 0.0];
                    assert!(seen(stance, pose) <= 0.0, "{pose:?}");
                }
            }
        }
        // Nor is it there for anyone who looks at the listener from outside.
        let mut outside = Camera::default();
        for preset in [Preset::Iso, Preset::Top, Preset::Back, Preset::Side] {
            outside.apply_preset(preset, 1.4);
            outside.advance(10.0);
            assert!(opacity(standing(), &view(&outside, vec2(840., 600.))) <= 0.0);
        }
    }

    #[test]
    fn looking_down_shows_the_body_and_looking_round_takes_it_away() {
        let whole = |pose| seen(standing(), pose) >= 1.0;
        for pose in [
            [0.0, -25.5, 0.0],
            [0.0, -85.0, 0.0],
            [70.0, -40.0, 0.0],
            [-99.0, -60.0, 0.0],
            [30.0, -50.0, 40.0],
        ] {
            assert!(whole(pose), "{pose:?}");
        }
        for pose in [
            [121.0, -40.0, 0.0],
            [180.0, -80.0, 0.0],
            [-150.0, -60.0, 0.0],
        ] {
            assert!(seen(standing(), pose) <= 0.0, "{pose:?}");
        }
        for (from, to) in [
            ([0.0, -12.0], [0.0, -23.0]),
            ([117.0, -45.0], [103.0, -45.0]),
        ] {
            let [less, more] = [from, to].map(|[yaw, pitch]| seen(standing(), [yaw, pitch, 0.0]));
            assert!(0.0 < less && less < more && more < 1.0, "{less} {more}");
        }
    }

    #[test]
    fn only_a_partial_fade_in_the_picture_needs_two_views() {
        let mut mesh = MeshBuilder::default();
        let aspect = 16. / 9.;
        let size = vec2(1920., 1080.);
        let image = image::RgbaImage::from_pixel(64, 64, image::Rgba([20, 240, 20, 16]));
        let skin = Skin::decode(&png(&image)).unwrap();
        let input = SceneInput {
            skin: Some(&skin),
            hide_objects: true,
            ..SceneInput::default()
        };
        for (yaw, pitch, visible, fading) in [
            (110., -60., true, true),
            (0., -60., true, false),
            (0., -15., false, false),
            (0., -55., false, false),
            (120.1, -60., false, false),
        ] {
            let camera = inside([yaw, pitch, 0.], 0., aspect);
            super::super::scene::build(&mut mesh, &camera, size, input);
            assert_eq!(!mesh.solid.is_empty(), visible);
            assert_eq!(!mesh.transparent.is_empty(), visible);
            assert_eq!(mesh.body_fade.is_some(), fading);
            assert!(mesh.faded.is_empty());
            if let Some(fade) = mesh.body_fade {
                assert_eq!(fade.solid_vertices, mesh.solid.len());
                assert!((fade.opacity - 0.5).abs() < 1e-5);
                assert!(mesh.transparent.iter().flatten().all(|v| v.colour[3] == 16));
            }
        }
    }

    #[test]
    fn the_figure_is_gone_before_its_owner_sees_their_body() {
        for flat in [false, true] {
            for preset in [Preset::Iso, Preset::Top, Preset::Back, Preset::Side] {
                let mut camera = Camera::default();
                if !flat {
                    camera.toggle_projection();
                }
                camera.apply_preset(preset, 1.4);
                camera.advance(10.0);
                camera.apply_preset(Preset::Listener, 1.4);
                let mut last = 0.0;
                for _ in 0..100 {
                    camera.look([20.0, -60.0, 0.0]);
                    let view = view(&camera, vec2(840., 600.));
                    let own = opacity(standing(), &view);
                    assert!(own <= 0.0 || figure_opacity(&view) <= 0.0, "both are there");
                    assert!(own >= last, "{own} after {last}");
                    last = own;
                    camera.advance(0.01);
                }
                assert!(last >= 1.0, "{preset:?}: {last}");
            }
        }
    }

    #[test]
    fn arriving_from_a_panned_view_keeps_the_body_hidden_until_the_eye_clears_it() {
        let size = vec2(840., 600.);
        let aspect = size.x / size.y;
        let stance = standing();
        let torso = Figure::body_in(stance.seen_from_within())[4];
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Back, aspect);
        camera.advance(1.);
        camera.pan([0., -1.2 * size.y / camera.ortho_height()], size.y);
        camera.zoom((0.7 / camera.ortho_height()).ln() / 0.0012);
        camera.apply_preset(Preset::Listener, aspect);
        camera.look([0., -45., 0.]);
        let mut crossed = false;
        for _ in 0..36 {
            camera.advance(1. / 60.);
            let view = view(&camera, size);
            let eye = view.eye.unwrap().position;
            if (0..3).all(|i| (eye[i] - torso.centre[i]).abs() < torso.size[i] / 2.) {
                crossed = true;
                assert!(opacity(stance, &view) <= 0., "inside torso at {eye:?}");
            }
            if opacity(stance, &view) > 0. {
                assert!(eye[1] > torso.centre[1] + torso.size[1] / 2.);
            }
        }
        assert!(crossed);
        assert!(opacity(stance, &view(&camera, size)) >= 1.);
    }

    /// The eye is where the head is. Between the two views it is not for a
    /// while, and the body would stand around it.
    #[test]
    fn switching_to_a_room_never_puts_the_eye_inside_the_body() {
        let room = room([7.0, 6.0, 3.2]);
        let down = view(&inside([0.0, -60.0, 0.0], 0.0, 1.4), vec2(840., 600.));
        let mut hidden = 0;
        for step in 0..=100_u8 {
            let progress = f32::from(step) / 100.0;
            let input = SceneInput {
                room: Some(InRoom {
                    view: &room,
                    progress,
                }),
                ..SceneInput::default()
            };
            let stages = Stages::at(progress);
            let stance = stance_of(input.room, stages);
            let own = opacity(stance, &down);
            if own <= 0.0 {
                hidden += 1;
                continue;
            }
            if step == 0 || step == 100 {
                assert!(own >= 1.0, "settled at {progress}");
            }
            let top = points(input, stages)
                .iter()
                .map(|point| point[1])
                .fold(f32::MIN, f32::max);
            assert!(top < -3.0 * stance.unit, "{top} at {progress}");
        }
        assert!(hidden > 50, "{hidden}");
    }

    /// The view begins at a distance that depends on nothing but this.
    #[test]
    fn nothing_of_the_listener_is_nearer_than_the_view_begins() {
        // Every texel is there, also on the clothes over the body.
        let opaque = image::RgbaImage::from_pixel(64, 64, image::Rgba([90, 120, 150, 255]));
        let skin = Skin::decode(&png(&opaque)).unwrap();
        let rooms = [[7.0, 6.0, 3.2], [20.0, 14.0, 6.0], [50.0, 50.0, 12.0]].map(room);
        for skin in [None, Some(&skin)] {
            for seated in [0.0, 1.0] {
                for room in [None].into_iter().chain(rooms.iter().map(Some)) {
                    let room = room.map(InRoom::settled);
                    let input = SceneInput {
                        skin,
                        room,
                        ..SceneInput::default()
                    };
                    let stages = Stages::at(room.map_or(0.0, |room| room.progress));
                    let stages = stages.with_seating(seated);
                    let unit = stance_of(room, stages).unit;
                    let points = points(input, stages);
                    assert!(points.len() >= 7 * 36);
                    let top = points.iter().map(|point| point[1]).fold(f32::MIN, f32::max);
                    assert!(top <= -params::LISTENER_SHOULDERS * unit, "{}", top / unit);
                    for (aspect, wheel, pose) in poses() {
                        let camera = inside(pose, wheel, aspect).of_listener(unit);
                        let eye = camera.eye(aspect).unwrap();
                        assert!(nearest_shoulder(&eye, aspect, unit) >= eye.near - 1e-6);
                        assert!(eye.near <= params::LISTENER_NEAR);
                    }
                }
            }
        }
    }

    fn poses() -> impl Iterator<Item = (f32, f32, [f32; 3])> {
        [0.5625, 1.0, 1.42, 16.0 / 9.0]
            .into_iter()
            .flat_map(|aspect| {
                [-1e5, 0.0, 1e5].into_iter().flat_map(move |wheel| {
                    [0.0_f32, -30.0, -60.0, -85.0]
                        .into_iter()
                        .flat_map(move |pitch| {
                            [0.0, 35.0].map(|roll| (aspect, wheel, [40.0, pitch, roll]))
                        })
                })
            })
    }

    /// How far ahead the level of the shoulders is where the picture meets it
    /// first, at one of its corners.
    fn nearest_shoulder(eye: &Eye, aspect: f32, unit: f32) -> f32 {
        let mut nearest = f32::INFINITY;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let [right, up, back] = eye.axes.map(|axis| axis[1]);
            let falls = back - eye.slope * (x * aspect * right + y * up);
            if falls > 0.0 {
                nearest = nearest.min(params::LISTENER_SHOULDERS * unit / falls);
            }
        }
        nearest
    }

    #[test]
    fn only_a_large_room_brings_the_view_nearer() {
        let near = |room: Option<&RoomView>, pitch| {
            let camera = inside([0.0, pitch, 0.0], 0.0, 1.42);
            let unit = room.map_or(standing().unit, |room| room.stance().unit);
            camera.of_listener(unit).eye(1.42).unwrap().near
        };
        let usual = params::LISTENER_NEAR.to_bits();
        let (small, large) = (room([7.0, 6.0, 3.2]), room([50.0, 40.0, 12.0]));
        for pitch in [30.0, 0.0, -50.0, -85.0] {
            assert_eq!(near(None, pitch).to_bits(), usual);
            assert_eq!(near(Some(&small), pitch).to_bits(), usual);
        }
        assert!(near(Some(&large), -50.0) < params::LISTENER_NEAR / 3.0);
    }
}
