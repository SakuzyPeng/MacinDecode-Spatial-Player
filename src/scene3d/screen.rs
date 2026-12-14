//! A display occupies visual space only. In particular, neither its size nor
//! its aim is the renderer's acoustic screen reference.
use super::{
    camera::Camera,
    mesh::{MeshBuilder, Rgb, ViewContext},
    scene::PANNER_BOX,
    switch::{InRoom, mix, mix3},
};
use crate::lyrics::layout::{Frame, Plane, rect};
use eframe::egui::{Color32, Rect};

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
    plane: Plane,
    reading: Option<Rect>,
    aspect: f32,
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
    // The outside display has its own camera-facing region. It is never
    // culled, projected through the listener, or affected by orbit and zoom.
    let strength = p.inset();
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
    let bottom = hi[1] - height * mix(0.37, 1., p.full);
    let top = hi[1];
    let aspect = layer.aspect * layer.scene_uv.aspect_ratio();
    let camera = camera.frame_display(aspect, [width, height, depth], strength);
    let facing = camera.direction()[2];
    if facing < -0.0001 {
        layer.visible = strength < 1.;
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
    let screen = layer.plane;
    let norm = glass.corners[0][3].max(0.01);
    layer.plane = Plane {
        aspect: mix(screen.aspect, glass.aspect, strength),
        corners: std::array::from_fn(|i| {
            std::array::from_fn(|k| {
                let mut projected = glass.corners[i][k];
                if k == 1 {
                    projected = projected * layer.scene_uv.height()
                        + (1. - 2. * layer.scene_uv.center().y) * glass.corners[i][3];
                }
                mix(screen.corners[i][k], projected / norm, strength)
            })
        }),
    };
    layer.visible = facing > 0.0001 || strength < 1.;
    layer.arrange(page);
    let board = Board {
        centre,
        bottom,
        top,
        z,
        width,
        depth: thickness,
        rim,
        cut: (strength > 0.99).then_some(bottom),
        plane: layer.plane,
        reading: layer
            .active_area()
            .filter(|_| layer.style.fade && layer.visible),
        aspect: layer.aspect,
        strength,
    };
    (camera, Some(board))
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
    pub fn obstructs(self, camera: &Camera, position: [f32; 3]) -> bool {
        let Some(area) = self.reading else {
            return false;
        };
        let stage = rect(0., 0., self.aspect, 1.);
        self.plane
            .unproject(camera.project(position, stage), stage)
            .is_some_and(|pos| area.expand2(eframe::egui::vec2(0.032, 0.065)).contains(pos))
    }
    pub fn fade(mesh: &mut MeshBuilder, first: usize) {
        let quads = mesh.solid[first..].as_chunks::<6>();
        debug_assert!(quads.1.is_empty());
        for mut quad in quads.0.iter().copied() {
            for v in &mut quad {
                v.colour[3] = 48;
            }
            mesh.transparent.push(quad);
        }
        mesh.solid.truncate(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Mode, Style, layout::Pose};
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
