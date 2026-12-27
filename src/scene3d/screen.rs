//! A display occupies visual space only. In particular, neither its size nor
//! its aim is the renderer's acoustic screen reference.
use super::{
    camera::Camera,
    listener::Eye,
    mesh::{MeshBuilder, Rgb, ViewContext},
    params,
    scene::{PANNER_BOX, standing_in},
    switch::{InRoom, mix, mix3},
};
use crate::lyrics::layout::{Frame, Plane, ease, rect};
use crate::room_package::Surface;
use eframe::egui::{Color32, Pos2, Rect};

/// Opening carved into the room's front wall for an embedded display niche.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cutout {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Board {
    centre: f32,
    bottom: f32,
    top: f32,
    z: f32,
    width: f32,
    depth: f32,
    rim: f32,
    dark: bool,
    pub cut: Option<Cutout>,
    /// Where the lyrics or the album are read, and how far objects in front of
    /// that have to fade.
    reading: Option<([Pos2; 4], f32)>,
    viewport: Rect,
    pub(super) opacity: f32,
    strength: f32,
}

/// Inset the architectural niche from the room's edges so the front wall's
/// border, skirting, and flanking acoustic panels remain visible.
fn niche_bounds(lo: [f32; 3], hi: [f32; 3], album: bool, full: f32) -> (f32, f32, f32, f32) {
    let room_width = hi[0] - lo[0];
    let room_height = hi[1] - lo[1];
    let width = room_width * (1. - 2. * 0.055);
    let top = hi[1] - room_height * 0.055;
    let full_bottom = lo[1] + room_height * 0.09;
    let compact_bottom = top - (top - full_bottom) * 0.40;
    let bottom = if album {
        full_bottom
    } else {
        mix(compact_bottom, full_bottom, full)
    };
    (f32::midpoint(lo[0], hi[0]), width, bottom, top)
}

/// Restore both the cube and its plate at grazing angles. The listener
/// can also turn until the nearest edge is level with the eye.
fn display_visibility(eye: Option<&Eye>, facing: f32, centre: f32, width: f32, z: f32) -> f32 {
    let ahead = eye.map_or(1., |eye| {
        let nearest = [-1., 1.].map(|side| eye.depth([centre + side * width * 0.5, 0., z]));
        ease(nearest[0].min(nearest[1]) / 0.25)
    });
    ease(facing / 0.12) * ahead
}

/// Wall artwork and embedded lyrics share a niche. While changing displays
/// the sum of their weights keeps the walls and camera from retracting.
fn niche_strength(layer: &Frame) -> (f32, bool, f32) {
    let p = layer.pose;
    // The outside display has its own camera-facing region. It is never
    // culled, projected through the listener, or affected by orbit and zoom.
    let wall = layer.art_mix.map_or_else(
        || {
            if layer.style.album_wall() {
                p.subtitle()
            } else {
                0.
            }
        },
        |a| a.wall,
    );
    let album = wall > 0. && (layer.art_mix.is_none() || (p.physical <= 0. && p.page <= 0.));
    let strength = if album {
        wall
    } else {
        (p.inset() + wall).min(1.)
    };
    (wall, album, strength)
}

/// Derive a framing camera without changing the user's camera. One matrix
/// drives objects, label positions, texture corners and pointer hit testing.
pub fn place(
    camera: Camera,
    room: Option<InRoom<'_>>,
    layer: Option<&mut Frame>,
    page: usize,
) -> (Camera, Option<Board>) {
    let camera = camera.of_listener(standing_in(room).unit);
    let Some(layer) = layer else {
        return (camera, None);
    };
    let p = layer.pose;
    layer.wall_opacity = 1.;
    layer.fade_strength = 1.;
    if layer.album_plane.take().is_some() {
        layer.cover = None;
    }
    let (wall, album, strength) = niche_strength(layer);
    if strength <= 0. {
        return (camera, None);
    }
    let (lo, hi) = room.map_or(PANNER_BOX, |inside| {
        let (min, max) = inside.view.bounds();
        let f = inside.stages().morph;
        (mix3(PANNER_BOX.0, min, f), mix3(PANNER_BOX.1, max, f))
    });
    let depth = hi[2] - lo[2];
    let thickness = depth * layer.style.depths[0].clamp(0.5, 6.) / 100.;
    let (centre, width, bottom, top) = niche_bounds(lo, hi, album, (p.full + wall).min(1.));
    let z = lo[2];
    let aspect = layer.aspect * layer.scene_uv.aspect_ratio();
    let camera = camera.frame_display(aspect, [hi[0] - lo[0], hi[1] - lo[1], depth], strength);
    let direction = camera.direction();
    let eye = camera.eye(aspect);
    // From far away the wall faces whoever looks from its side of the room; an
    // eye near it, whichever side of it that is on.
    let facing = eye.map_or(direction[2], |eye| eye.position[2] - z);
    if let Some(room) = room {
        let opacity = room.view.opacity(Surface::Front, direction, eye.as_ref());
        layer.wall_opacity = mix(1., opacity, room.stages().rise);
    }
    if facing < -0.0001 {
        layer.visible = album || p.inset() < 1.;
        layer.fade_strength = 0.;
        return (camera, None);
    }
    let rim = (thickness * 0.35)
        .max((top - bottom).min(width) * 0.022)
        .min((top - bottom) * 0.048)
        .min(width * 0.04);
    let matrix = camera.view_projection(aspect);
    let x = width * 0.5 - rim;
    let corner = |u: f32, y: f32| {
        std::array::from_fn(|k| {
            matrix[k] * (centre + u)
                + matrix[4 + k] * y
                + matrix[8 + k] * (z - thickness * 0.44)
                + matrix[12 + k]
        })
    };
    let glass = Plane {
        corners: [
            corner(-x, top - rim),
            corner(x, top - rim),
            corner(-x, bottom + rim),
        ],
        aspect: 2. * x / (top - bottom - 2. * rim),
    };
    let plane = project_display(layer, glass, if album { 1. } else { p.inset() });
    if !album && wall > 0. && facing > 0.0001 {
        layer.fading_wall = Some(project_display(layer, glass, 1.));
    }
    if album {
        if facing > 0.0001 {
            layer.mount_album(plane);
        }
    } else {
        layer.plane = plane;
        layer.visible = facing > 0.0001 || p.inset() < 1.;
        layer.arrange(page);
    }
    let canvas = rect(0., 0., layer.aspect, 1.);
    layer.fade_strength = if album && layer.album_plane.is_none() {
        0.
    } else {
        strength * layer.wall_opacity * display_visibility(eye.as_ref(), facing, centre, width, z)
    };
    let board = Board {
        centre,
        bottom,
        top,
        z,
        width,
        depth: thickness,
        rim,
        dark: layer.style.dark_screen,
        cut: (strength > 0.99).then_some(Cutout {
            left: centre - width * 0.5,
            right: centre + width * 0.5,
            bottom,
            top,
        }),
        reading: layer.protected_quad(canvas),
        viewport: layer.scene_rect(canvas),
        opacity: layer.wall_opacity,
        strength,
    };
    (camera, Some(board))
}

/// Map the 3D camera viewport into the full composition, keeping the
/// original homogeneous W for perspective-correct text and hit testing.
fn project_display(layer: &Frame, glass: Plane, blend: f32) -> Plane {
    let screen = layer.plane;
    let norm = glass.corners[0][3].max(0.01);
    Plane {
        aspect: mix(screen.aspect, glass.aspect, blend),
        corners: std::array::from_fn(|i| {
            std::array::from_fn(|k| {
                let mut projected = glass.corners[i][k];
                if k == 1 {
                    projected = projected * layer.scene_uv.height()
                        + (1. - 2. * layer.scene_uv.center().y) * glass.corners[i][3];
                }
                mix(screen.corners[i][k], projected / norm, blend)
            })
        }),
    }
}

impl Board {
    pub fn shell(self, mesh: &mut MeshBuilder, view: &ViewContext) {
        let Self {
            top,
            bottom,
            z,
            centre,
            width,
            depth,
            rim,
            dark,
            strength,
            ..
        } = self;
        let height = top - bottom;
        let mid = f32::midpoint(top, bottom);
        let (outer_trim, inner_reveal, back_plate) = if dark {
            (
                Rgb::from_color32(Color32::from_rgb(122, 110, 96)),
                Rgb::from_color32(Color32::from_rgb(38, 33, 28)),
                Rgb::from_color32(Color32::from_rgb(48, 43, 38)),
            )
        } else {
            (
                Rgb::from_color32(Color32::from_rgb(132, 118, 100)),
                Rgb::from_color32(Color32::from_rgb(72, 62, 52)),
                Rgb::from_color32(Color32::from_rgb(88, 78, 66)),
            )
        };
        // Back plate sits behind the recessed glass plane (z - 0.44 * depth).
        if strength > 0.998 {
            mesh.add_box(
                [centre, mid, z - depth * 0.84],
                [width, height, depth * 0.32],
                back_plate,
                view,
            );
        }
        // Outer architectural surround flush with the front wall plane.
        let trim = rim * 0.58;
        let trim_depth = depth * 0.48;
        for sign in [-1., 1.] {
            mesh.add_box(
                [
                    centre + sign * (width - trim) * 0.5,
                    mid,
                    z - trim_depth * 0.5,
                ],
                [trim * strength, height, trim_depth],
                outer_trim,
                view,
            );
            mesh.add_box(
                [
                    centre,
                    mid + sign * (height - trim) * 0.5,
                    z - trim_depth * 0.5,
                ],
                [width - 2. * trim, trim * strength, trim_depth],
                outer_trim,
                view,
            );
        }
        // Stepped inner shadow reveal framing the recessed slate / paper panel.
        let reveal = rim - trim;
        let inner_w = width - 2. * trim;
        let inner_h = height - 2. * trim;
        let reveal_depth = depth * 0.60;
        let reveal_z = z - depth * 0.38;
        for sign in [-1., 1.] {
            mesh.add_box(
                [centre + sign * (inner_w - reveal) * 0.5, mid, reveal_z],
                [reveal * strength, inner_h, reveal_depth],
                inner_reveal,
                view,
            );
            mesh.add_box(
                [centre, mid + sign * (inner_h - reveal) * 0.5, reveal_z],
                [inner_w - 2. * reveal, reveal * strength, reveal_depth],
                inner_reveal,
                view,
            );
        }
    }
    /// Approximate the fraction of a projected cube covering the place of the
    /// current line. Work in screen space so a grazing view cannot turn a small
    /// camera movement into a jump across the display's local coordinates.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the fade removes at most 207 of 255 alpha levels"
    )]
    pub(super) fn object_fade(&self, camera: &Camera, position: [f32; 3]) -> u8 {
        let Some((corners, amount)) = self.reading else {
            return 0;
        };
        let shape = self.viewport.aspect_ratio();
        if !camera.faces(position, shape) {
            return 0;
        }
        let centre = camera.project(position, self.viewport);
        // How large the cube is drawn, wherever it is seen from.
        let height = camera.eye(shape).map_or(camera.ortho_height(), |eye| {
            2. * eye.slope * eye.depth(position)
        });
        let edge = params::OBJECT_EDGE * self.viewport.height() / height;
        let inside = |i: usize| {
            let inward = (corners[i] - corners[(i + 1) % 4]).rot90().normalized();
            ease(0.5 + (centre - corners[i]).dot(inward) / edge)
        };
        // Opposing edges converge as the display turns edge-on.
        let vertical = (inside(0) + inside(2) - 1.).max(0.);
        let horizontal = (inside(1) + inside(3) - 1.).max(0.);
        (207. * amount * vertical * horizontal).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Mode, Style, layout::Pose};
    use crate::scene3d::room::RoomView;
    fn song(art: bool) -> std::sync::Arc<Assets> {
        std::sync::Arc::new(Assets {
            title: "Album display".into(),
            artist: "Test".into(),
            lyrics: LyricsDocument::parse(b"[00:00]song\n[00:00]translation"),
            art: art.then(|| {
                std::sync::Arc::new(crate::lyrics::TrackArtwork {
                    size: [8, 6],
                    rgba: vec![255; 8 * 6 * 4],
                })
            }),
            ..Default::default()
        })
    }
    fn point(plane: Plane, local: eframe::egui::Pos2, canvas: Rect) -> eframe::egui::Pos2 {
        let [x, y, _, w] = plane.map(local);
        canvas.min + eframe::egui::vec2(1. + x / w, 1. - y / w) * canvas.size() * 0.5
    }
    #[test]
    fn room_cutaway_only_fades_content_attached_to_the_front_wall() {
        let geometry =
            crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST)
                .unwrap();
        let view = RoomView::new(&geometry, Some(1.5));
        let camera = Camera::default().with_angles(82.5, 0.);
        let room = Some(InRoom::settled(&view));
        let opacity = RoomView::surface_opacity(Surface::Front, camera.direction());
        assert!((0.45..0.55).contains(&opacity));
        for (mode, outside) in [
            (Mode::Screen, false),
            (Mode::Wall, false),
            (Mode::Subtitles, false),
            (Mode::Wall, true),
        ] {
            let style = Style {
                mode,
                outside,
                wall_cover: true,
                ..Default::default()
            };
            let mut frame = Frame::new(song(true), style, Pose::of(style), 1000, 0, 1.7);
            let (_, board) = place(camera, room, Some(&mut frame), 0);
            if outside {
                assert!(board.is_none());
            } else {
                let board = board.unwrap();
                assert!((board.opacity - opacity).abs() < 1e-6);
                assert!((frame.wall_opacity - opacity).abs() < 1e-6);
                let (_, amount) = frame.protected(rect(0., 0., 1700., 1000.)).unwrap();
                assert!((amount - opacity).abs() < 1e-6);
                assert!((board.reading.unwrap().1 - amount).abs() < 1e-6);
            }
            let expected = if outside || mode == Mode::Subtitles {
                1.
            } else {
                opacity
            };
            assert!((frame.display_alpha() - expected).abs() < 1e-6);
        }
        // At a grazing angle the projected rectangle can still hide an
        // entire plate, even though the display has almost disappeared.
        let style = Style {
            mode: Mode::Screen,
            ..Default::default()
        };
        let mut frame = Frame::new(song(true), style, Pose::of(style), 1000, 0, 16. / 9.);
        let (_, board) = place(camera.with_angles(87., 0.), room, Some(&mut frame), 0);
        let (area, amount) = frame.protected(rect(0., 0., 1920., 1080.)).unwrap();
        assert!(area.width() > 25. && amount > 0. && amount < 0.05);
        assert!((board.unwrap().reading.unwrap().1 - amount).abs() < 1e-6);
    }

    #[test]
    fn embedded_displays_fade_gradually_across_the_reading_area_and_side_view() {
        let data = song(true);
        let mut camera = Camera::default();
        for _ in 0..2 {
            for (mode, x, y) in [
                (Mode::Screen, 0.5, 0.25),
                (Mode::Wall, 0.5, 0.09),
                (Mode::Subtitles, 0.25, 0.06),
            ] {
                let mut style = Style {
                    mode,
                    wall_cover: true,
                    ..Style::default()
                };
                let fade_at = |style, yaw, z| {
                    let mut layer = Frame::new(data.clone(), style, Pose::of(style), 1000, 0, 1.7);
                    let (view, board) =
                        place(camera.with_angles(yaw, 0.), None, Some(&mut layer), 0);
                    board.map_or(0, |b| b.object_fade(&view, [x, y, z]))
                };
                // A cube on the front wall can stay over the display right
                // up to the cutaway. One mid-room crosses its side first.
                for z in [0., PANNER_BOX.0[2]] {
                    let mut previous = fade_at(style, 0., z);
                    assert!(
                        previous > 180,
                        "{mode:?}: expected a faded cube over the display"
                    );
                    for step in 1..=728_u16 {
                        let yaw = f32::from(step) / 8.;
                        let fade = fade_at(style, yaw, z);
                        assert!(
                            previous.abs_diff(fade) < 20,
                            "{mode:?} {yaw}°: fade jumped from {previous} to {fade}"
                        );
                        previous = fade;
                    }
                    assert_eq!(previous, 0);
                }
                style.fade = false;
                assert_eq!(fade_at(style, 0., 0.), 0);
            }
            camera.toggle_projection();
        }
    }

    #[test]
    fn objects_stay_out_of_the_way_from_line_to_line_and_come_back_in_a_long_rest() {
        // A line without a translation, short rests, an empty cue, and then
        // five seconds without a word.
        let lyrics = "[00:01]one[00:02]\n[00:01]eins\n[00:02.500]two\n[00:03]three[00:04]\n\
            [00:03]drei\n[00:04.200]\n[00:06]four[00:07]\n[00:06]vier\n\
            [00:12]five[00:13]\n[00:12]fuenf";
        let song = |lyrics: &str| {
            std::sync::Arc::new(Assets {
                lyrics: LyricsDocument::parse(lyrics.as_bytes()),
                ..Default::default()
            })
        };
        let (timed, plain) = (song(lyrics), song("one\ntwo\nthree"));
        for (mode, reading) in [(Mode::Screen, 0.25), (Mode::Wall, 0.09)] {
            let style = Style {
                mode,
                delay: 0,
                ..Style::default()
            };
            let camera = Camera::default().with_angles(0., 0.);
            let fade = |song: &std::sync::Arc<Assets>, y: f32, ms: i64| {
                let mut layer = Frame::new(song.clone(), style, Pose::of(style), ms, 0, 1.7);
                let (view, board) = place(camera, None, Some(&mut layer), 0);
                board.unwrap().object_fade(&view, [0.5, y, 0.])
            };
            let whole = fade(&timed, reading, 1_500);
            assert!(whole > 180, "{mode:?}: {whole}");
            // Wherever a cube is, over the current line, the next or between.
            for step in 0..8_u8 {
                let y = reading - f32::from(step) * 0.05;
                let mut previous = 0;
                for ms in (0..14_000).step_by(5) {
                    let now = fade(&timed, y, ms);
                    assert!(
                        now.abs_diff(previous) < 6,
                        "{mode:?} {y} {ms}: {previous} {now}"
                    );
                    previous = now;
                    // Nothing changes with the lines themselves.
                    if (1_000..=7_000).contains(&ms) || (12_000..=13_000).contains(&ms) {
                        assert_eq!(now, fade(&timed, y, 1_500), "{mode:?} {y} {ms}");
                    }
                    if (7_450..=11_550).contains(&ms) || ms <= 550 {
                        assert_eq!(now, 0, "{mode:?} {y} {ms}");
                    }
                }
            }
            for ms in [775, 7_225, 11_775] {
                let half = fade(&timed, reading, ms);
                assert!(half.abs_diff(whole / 2) < 4, "{mode:?} {ms}: {half}");
            }
            // Plain text has no clock and is there to be read all the time.
            let chosen = fade(&plain, reading, 0);
            assert!(chosen > 100 && chosen == fade(&plain, reading, 60_000));
        }
    }

    #[test]
    fn the_screen_stays_clear_until_the_delayed_translation_leaves() {
        use crate::lyrics::Translation;
        let song = |lyrics: &str| {
            std::sync::Arc::new(Assets {
                lyrics: LyricsDocument::parse(lyrics.as_bytes()),
                ..Default::default()
            })
        };
        let last = song("[00:01]one[00:03.100]\n[00:01]eins\n[00:08]three");
        // A line without a translation sends the last one away.
        let cut = song("[00:01]one\n[00:01]eins\n[00:03]two[00:03.100]\n[00:08]three");
        let camera = Camera::default().with_angles(0., 0.);
        for (data, mode, translation, delay, end) in [
            (&last, Mode::Screen, Translation::All, 180, 3_280),
            (&last, Mode::Screen, Translation::Current, 600, 3_700),
            (&last, Mode::Screen, Translation::All, 600, 3_700),
            (&last, Mode::Screen, Translation::None, 600, 3_100),
            (&last, Mode::Screen, Translation::Only, 600, 3_100),
            (&last, Mode::Wall, Translation::All, 600, 3_100),
            (&cut, Mode::Screen, Translation::All, 600, 3_100),
        ] {
            let style = Style {
                mode,
                delay,
                translation,
                ..Default::default()
            };
            let sample = |ms| {
                let mut frame = Frame::new(data.clone(), style, Pose::of(style), ms, 0, 1.7);
                let (view, board) = place(camera, None, Some(&mut frame), 0);
                if end > 3_100 && (3_100..end).contains(&ms) {
                    assert!(frame.rows.iter().any(|r| r.active && r.translated));
                }
                let y = if mode == Mode::Wall { 0.09 } else { 0.25 };
                board.unwrap().object_fade(&view, [0.5, y, 0.])
            };
            let whole = sample(2_500);
            assert!(whole > 180);
            for ms in (3_100..=end).step_by(10) {
                assert_eq!(sample(ms), whole, "{mode:?} {translation:?} {ms}");
            }
            assert!(sample(end + 225).abs_diff(whole / 2) < 3);
            assert_eq!(sample(end + 450), 0);
        }
    }

    #[test]
    fn album_wall_and_subtitle_card_keep_separate_projection_and_hit_areas() {
        use crate::lyrics::layout::Target;
        let style = Style {
            mode: Mode::Subtitles,
            hide_objects: true,
            wall_cover: true,
            ..Style::default()
        };
        let canvas = rect(12., 54., 820., 510.);
        let mut camera = Camera::default();
        for _ in 0..2 {
            let mut frame = Frame::new(
                song(true),
                style,
                Pose::of(style),
                1300,
                0,
                canvas.aspect_ratio(),
            );
            let before = frame.plane.corners;
            let (_, board) = place(camera.with_angles(0., 12.), None, Some(&mut frame), 0);
            assert!(board.is_some() && frame.style.hides_objects());
            let cover = frame.cover.unwrap();
            let center = point(frame.cover_plane(), cover.center(), canvas);
            assert_eq!(frame.hit(center, canvas), Some(Target::Cover));
            let line = point(frame.plane, frame.rows[0].area.center(), canvas);
            assert!(line.y > frame.scene_rect(canvas).bottom());
            assert_eq!(frame.hit(line, canvas), Some(Target::Line(0)));
            let (_, back) = place(camera.with_angles(180., 0.), None, Some(&mut frame), 0);
            assert!(back.is_none() && frame.cover.is_none() && frame.visible);
            assert_eq!(frame.plane.corners, before);
            assert_eq!(frame.hit(line, canvas), Some(Target::Line(0)));
            camera.toggle_projection();
        }
        let mut missing = Frame::new(song(false), style, Pose::of(style), 1300, 0, 1.6);
        let (_, board) = place(camera, None, Some(&mut missing), 0);
        assert!(board.is_none() && !missing.style.hides_objects());
    }
    #[test]
    fn the_listener_reads_and_presses_the_wall_wherever_they_look() {
        use crate::lyrics::layout::Target;
        use crate::scene3d::camera::Preset;
        let style = Style {
            mode: Mode::Wall,
            ..Style::default()
        };
        let canvas = rect(12., 54., 820., 510.);
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Listener, canvas.aspect_ratio());
        camera.advance(9.);
        let look = |yaw: f32, pitch: f32| {
            let mut frame = Frame::new(
                song(true),
                style,
                Pose::of(style),
                1000,
                0,
                canvas.aspect_ratio(),
            );
            let mut camera = camera;
            camera.look([yaw, pitch, 0.]);
            let (camera, board) = place(camera, None, Some(&mut frame), 0);
            (
                camera,
                frame,
                board.expect("the wall is never cut away from inside"),
            )
        };

        // Facing it, the whole display is in the picture and reads left to right.
        let (camera, frame, board) = look(0., 0.);
        for corner in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let at = point(frame.plane, corner.into(), canvas);
            assert!(canvas.contains(at), "{corner:?} is at {at:?}");
        }
        let line = point(frame.plane, frame.rows[0].area.center(), canvas);
        assert_eq!(frame.hit(line, canvas), Some(Target::Line(0)));
        let cover = point(frame.plane, frame.cover.unwrap().center(), canvas);
        assert_eq!(frame.hit(cover, canvas), Some(Target::Cover));
        // A cube between the listener and the line gives way, one behind does not.
        let over = |z: f32| {
            let [x, y] = {
                let at = (line - canvas.center()) / (canvas.height() / 2.);
                let eye = camera.eye(canvas.aspect_ratio()).unwrap();
                [at.x * eye.slope, -at.y * eye.slope]
            };
            board.object_fade(&camera, [x * z, y * z, -z])
        };
        assert!(over(0.7) > 150, "{}", over(0.7));
        assert_eq!(over(-0.7), 0);

        // To the side it is still where it was, and nothing is pressed or
        // faded by what has left the picture.
        for yaw in [35., -35.] {
            let (_, frame, _) = look(yaw, 10.);
            let line = point(frame.plane, frame.rows[0].area.center(), canvas);
            assert_eq!(
                frame.hit(line, canvas),
                Some(Target::Line(0)),
                "{yaw}: {line:?}"
            );
        }
        for yaw in [100., 180., -140.] {
            let (camera, frame, board) = look(yaw, 0.);
            for x in 0..=20_u8 {
                for y in 0..=12_u8 {
                    let at = canvas.min
                        + eframe::egui::vec2(f32::from(x) / 20., f32::from(y) / 12.)
                            * canvas.size();
                    assert_eq!(frame.hit(at, canvas), None, "{yaw}: {at:?}");
                    assert!(!frame.can_browse(at, canvas));
                }
            }
            assert_eq!(frame.protected(canvas), None);
            assert_eq!(board.object_fade(&camera, [0., 0., -0.7]), 0);
        }
    }

    #[test]
    fn artwork_alone_centers_on_each_display_without_a_caption_card() {
        use crate::lyrics::layout::Target;
        let mut data = song(true);
        std::sync::Arc::get_mut(&mut data).unwrap().lyrics = None;
        let outer = rect(12., 54., 820., 510.);
        for mode in [Mode::Subtitles, Mode::Screen, Mode::Wall, Mode::Page] {
            for outside in [false, true] {
                let style = Style {
                    mode,
                    outside,
                    wall_cover: true,
                    screen_cover: true,
                    hide_objects: true,
                    ..Default::default()
                }
                .for_assets(Some(&data));
                assert_eq!(style.mode, mode);
                let mut frame = Frame::new(
                    data.clone(),
                    style,
                    Pose::of(style),
                    0,
                    0,
                    outer.aspect_ratio(),
                );
                assert!(frame.video_card.is_none());
                let (canvas, card) = frame.fit_player(outer, 19., 0);
                assert!(card.is_none());
                assert!((frame.scene_rect(canvas).bottom() - canvas.bottom()).abs() < 0.001);
                let camera = Camera::default().with_angles(0., 12.);
                let (_, board) = place(camera, None, Some(&mut frame), 0);
                assert_eq!(board.is_some(), style.embedded());
                assert_eq!(frame.style.hides_objects(), style.embedded());
                assert!(frame.rows.is_empty());
                let cover = frame.cover.unwrap();
                let plane = frame.cover_plane();
                assert!((cover.center().x - 0.5).abs() < 0.001);
                assert!((cover.aspect_ratio() * plane.aspect - 8. / 6.).abs() < 0.001);
                let center = point(plane, cover.center(), canvas);
                assert_eq!(frame.hit(center, canvas), Some(Target::Cover));
                assert!(frame.protected(canvas).unwrap().0.contains(center));
            }
        }
    }

    #[test]
    fn screen_art_sits_left_of_both_lines_and_missing_art_gives_the_space_back() {
        use crate::lyrics::layout::Target;
        for outside in [false, true] {
            let style = Style {
                mode: Mode::Screen,
                outside,
                screen_cover: true,
                ..Style::default()
            };
            let canvas = rect(0., 0., 1024., 640.);
            for art in [true, false] {
                let mut frame = Frame::new(
                    song(art),
                    style,
                    Pose::of(style),
                    1300,
                    0,
                    canvas.aspect_ratio(),
                );
                let _ = place(Camera::default(), None, Some(&mut frame), 0);
                assert_eq!(frame.cover.is_some(), art);
                assert_eq!(frame.rows.len(), 2);
                if let Some(cover) = frame.cover {
                    assert!(frame.rows.iter().all(|r| r.area.left() > cover.right()));
                    assert_eq!(
                        frame.hit(point(frame.plane, cover.center(), canvas), canvas),
                        Some(Target::Cover)
                    );
                } else {
                    assert!(frame.rows.iter().all(|r| r.area.width() > 0.90));
                }
            }
        }
    }
    #[test]
    fn floating_plane_stays_readable_under_orbit_pan_zoom_and_projection_changes() {
        let data = std::sync::Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]sample"),
            ..Default::default()
        });
        for mode in [Mode::Screen, Mode::Wall] {
            for aspect in [0.5625, 1., 1.78, 2.5] {
                let style = Style {
                    mode,
                    outside: true,
                    ..Default::default()
                };
                let mut camera = Camera::default();
                let mut layer = Frame::new(data.clone(), style, Pose::of(style), 890, 0, aspect);
                let expected = layer.plane.corners;
                for yaw in (0_u16..=360).step_by(15) {
                    camera =
                        camera.with_angles(f32::from(yaw), if yaw % 2 == 0 { 89. } else { -80. });
                    camera.toggle_projection();
                    camera.pan([300., -200.], 300.);
                    camera.zoom(if yaw % 2 == 0 { 5000. } else { -5000. });
                    let _ = place(camera, None, Some(&mut layer), 0);
                    assert!(layer.visible);
                    assert_eq!(layer.plane.corners, expected);
                    assert!(
                        layer
                            .plane
                            .corners
                            .iter()
                            .all(|p| p[0].abs() < 1. && p[1].abs() < 1.)
                    );
                    assert!(!layer.rows.is_empty());
                }
            }
        }
    }
    #[test]
    fn camera_never_changes_the_chosen_mode() {
        let data = std::sync::Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]one"),
            ..Assets::default()
        });
        for mode in [Mode::Wall, Mode::Screen] {
            for outside in [false, true] {
                let style = Style {
                    mode,
                    outside,
                    ..Style::default()
                };
                let mut camera = Camera::default();
                for _ in 0..2 {
                    for (angle, visible) in [(0., true), (90., false), (180., false), (325., true)]
                    {
                        let mut frame =
                            Frame::new(data.clone(), style, Pose::of(style), 900, 0, 1.78);
                        let (_, board) =
                            place(camera.with_angles(angle, 10.), None, Some(&mut frame), 0);
                        assert_eq!(frame.style.mode, mode);
                        assert_eq!(frame.visible, outside || visible);
                        if outside {
                            assert!(board.is_none());
                            assert!(frame.scene_uv.top() > 0.);
                            assert!(frame.plane.corners[2][1] > 1. - 2. * frame.scene_uv.top());
                        } else if visible {
                            let board = board.unwrap();
                            assert!((board.depth - 0.06).abs() < 1e-5);
                            assert!(board.cut.is_some());
                        }
                        if frame.visible {
                            let q = frame.plane.map(eframe::egui::pos2(0.55, 0.31));
                            let pos = eframe::egui::pos2(
                                f32::midpoint(q[0] / q[3], 1.),
                                (1. - q[1] / q[3]) * 0.5,
                            );
                            let hit = frame.plane.unproject(pos, rect(0., 0., 1., 1.)).unwrap();
                            assert!((hit.x - 0.55).abs() < 0.001 && (hit.y - 0.31).abs() < 0.001);
                        }
                    }
                    camera.toggle_projection();
                }
            }
        }
    }

    #[test]
    fn embedded_niche_leaves_wall_margins_and_builds_stepped_warm_shell() {
        let data = song(true);
        let camera = Camera::default().with_angles(0., 10.);
        for dark_screen in [true, false] {
            let style = Style {
                mode: Mode::Wall,
                dark_screen,
                ..Style::default()
            };
            let mut frame = Frame::new(data.clone(), style, Pose::of(style), 900, 0, 1.78);
            let (_, board) = place(camera, None, Some(&mut frame), 0);
            let board = board.unwrap();
            let cut = board.cut.unwrap();
            assert!(cut.left > PANNER_BOX.0[0] && cut.right < PANNER_BOX.1[0]);
            assert!(cut.bottom > PANNER_BOX.0[1] && cut.top < PANNER_BOX.1[1]);
            let mut mesh = MeshBuilder::default();
            let view = ViewContext {
                direction: camera.direction(),
                degeneracy: 0.0,
                world_units_per_point: 0.005,
                eye: None,
                ink: Rgb::from_color32(crate::theme::INK),
                stage: Rgb::from_color32(crate::theme::STAGE),
            };
            board.shell(&mut mesh, &view);
            // Back plate + 4 outer trim bars + 4 inner reveal bars = 9 boxes.
            assert!(!mesh.solid.is_empty());
            for v in &mesh.solid {
                assert!(
                    v.colour[0] >= v.colour[2],
                    "shell colour {:?} should stay warm",
                    v.colour
                );
            }
        }
    }
}
