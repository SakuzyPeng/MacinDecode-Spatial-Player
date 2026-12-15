//! A display occupies visual space only. In particular, neither its size nor
//! its aim is the renderer's acoustic screen reference.
use super::{
    camera::Camera,
    mesh::{MeshBuilder, Rgb, ViewContext},
    params,
    room::RoomView,
    scene::PANNER_BOX,
    switch::{InRoom, mix, mix3},
};
use crate::lyrics::layout::{Frame, Plane, ease, rect};
use crate::room_package::Surface;
use eframe::egui::{Color32, Pos2, Rect};

#[derive(Clone, Copy, Debug)]
pub struct Board {
    centre: f32,
    bottom: f32,
    top: f32,
    z: f32,
    width: f32,
    depth: f32,
    rim: f32,
    pub cut: Option<f32>,
    reading: Option<[Pos2; 4]>,
    viewport: Rect,
    fade_strength: f32,
    pub(super) opacity: f32,
    strength: f32,
}

/// Derive a framing camera without changing the user's camera. One matrix
/// drives objects, label positions, texture corners and pointer hit testing.
pub fn place(
    camera: Camera,
    room: Option<InRoom<'_>>,
    layer: Option<&mut Frame>,
    page: usize,
) -> (Camera, Option<Board>) {
    let Some(layer) = layer else {
        return (camera, None);
    };
    let p = layer.pose;
    layer.wall_opacity = 1.;
    if layer.album_plane.take().is_some() {
        layer.cover = None;
    }
    // The outside display has its own camera-facing region. It is never
    // culled, projected through the listener, or affected by orbit and zoom.
    let album = layer.style.album_wall() && p.subtitle() > 0.;
    let strength = if album { p.subtitle() } else { p.inset() };
    if strength <= 0. {
        return (camera, None);
    }
    let (lo, hi) = room.map_or(PANNER_BOX, |inside| {
        let (min, max) = inside.view.bounds();
        let f = inside.stages().morph;
        (mix3(PANNER_BOX.0, min, f), mix3(PANNER_BOX.1, max, f))
    });
    let width = hi[0] - lo[0];
    let height = hi[1] - lo[1];
    let depth = hi[2] - lo[2];
    let thickness = depth * layer.style.depths[0].clamp(0.5, 6.) / 100.;
    let centre = f32::midpoint(lo[0], hi[0]);
    let z = lo[2];
    let bottom = if album {
        lo[1]
    } else {
        hi[1] - height * mix(0.37, 1., p.full)
    };
    let top = hi[1];
    let aspect = layer.aspect * layer.scene_uv.aspect_ratio();
    let camera = camera.frame_display(aspect, [width, height, depth], strength);
    let direction = camera.direction();
    let facing = direction[2];
    if let Some(room) = room {
        let opacity = RoomView::surface_opacity(Surface::Front, direction);
        layer.wall_opacity = mix(1., opacity, room.stages().rise);
    }
    if facing < -0.0001 {
        layer.visible = album || strength < 1.;
        return (camera, None);
    }
    let rim = (thickness * 0.25)
        .min((top - bottom) * 0.045)
        .min(width * 0.04);
    let matrix = camera.view_projection(aspect);
    let x = width * 0.5 - rim;
    let corner = |u: f32, y: f32| {
        std::array::from_fn(|k| {
            matrix[k] * (centre + u)
                + matrix[4 + k] * y
                + matrix[8 + k] * (z - thickness * 0.24)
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
    let plane = project_display(layer, glass, if album { 1. } else { strength });
    if album {
        if facing > 0.0001 {
            layer.mount_album(plane);
        }
    } else {
        layer.plane = plane;
        layer.visible = facing > 0.0001 || strength < 1.;
        layer.arrange(page);
    }
    let canvas = rect(0., 0., layer.aspect, 1.);
    let reading = if album && layer.album_plane.is_none() {
        None
    } else {
        layer.protected_quad(canvas)
    };
    let board = Board {
        centre,
        bottom,
        top,
        z,
        width,
        depth: thickness,
        rim,
        cut: (strength > 0.99).then_some(bottom),
        reading,
        viewport: layer.scene_rect(canvas),
        // Restore opacity before the front wall is cut away, including in
        // perspective where the glass can still project to a visible sliver.
        fade_strength: strength * ease(facing / 0.12) * layer.wall_opacity,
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
            strength,
            ..
        } = self;
        let height = top - bottom;
        let mid = f32::midpoint(top, bottom);
        let frame = Rgb::from_color32(Color32::from_rgb(92, 85, 76));
        let lip = Rgb::from_color32(Color32::from_rgb(34, 38, 51));
        // Thin returns remain visible edge-on. The glass occupies the
        // opening only, with the back plate on the far side of the glass.
        if strength > 0.998 {
            mesh.add_box(
                [centre, mid, z - depth * 0.75],
                [width, height, depth * 0.5],
                lip,
                view,
            );
        }
        for sign in [-1., 1.] {
            mesh.add_box(
                [centre + sign * (width - rim) * 0.5, mid, z - depth * 0.5],
                [rim * strength, height, depth],
                frame,
                view,
            );
            mesh.add_box(
                [centre, mid + sign * (height - rim) * 0.5, z - depth * 0.5],
                [width - 2. * rim, rim * strength, depth],
                frame,
                view,
            );
        }
    }
    /// Approximate the fraction of a projected cube covering the current
    /// line. Work in screen space so a grazing view cannot turn a small
    /// camera movement into a jump across the display's local coordinates.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the fade removes at most 207 of 255 alpha levels"
    )]
    pub(super) fn object_fade(&self, camera: &Camera, position: [f32; 3]) -> u8 {
        let Some(corners) = self.reading else {
            return 0;
        };
        let centre = camera.project(position, self.viewport);
        let edge = params::OBJECT_EDGE * self.viewport.height() / camera.ortho_height();
        let inside = |i: usize| {
            let inward = (corners[i] - corners[(i + 1) % 4]).rot90().normalized();
            ease(0.5 + (centre - corners[i]).dot(inward) / edge)
        };
        // Opposing edges converge as the display turns edge-on.
        let vertical = (inside(0) + inside(2) - 1.).max(0.);
        let horizontal = (inside(1) + inside(3) - 1.).max(0.);
        (207. * self.fade_strength * vertical * horizontal).round() as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Mode, Style, layout::Pose};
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
                assert!((board.unwrap().opacity - opacity).abs() < 1e-6);
                assert!((frame.wall_opacity - opacity).abs() < 1e-6);
            }
            let expected = if outside || mode == Mode::Subtitles {
                1.
            } else {
                opacity
            };
            assert!((frame.display_alpha() - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn embedded_displays_fade_gradually_across_the_reading_area_and_side_view() {
        let data = song(true);
        let mut camera = Camera::default();
        for _ in 0..2 {
            for (mode, y) in [
                (Mode::Screen, 0.28),
                (Mode::Wall, 0.13),
                (Mode::Subtitles, 0.10),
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
                    board.map_or(0, |b| b.object_fade(&view, [0.5, y, z]))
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
                assert!(frame.protected(canvas).unwrap().contains(center));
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
}
