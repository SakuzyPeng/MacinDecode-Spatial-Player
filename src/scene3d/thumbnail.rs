//! The playback bar's live stage thumbnail (`docs/LIBRARY_PLAN.md`, the
//! playback bar's left zone): the room, the listener and the objects at a
//! fixed ISO view, read from the scene-view mirror the stage reads, never
//! from the FIFO.
//!
//! At 60 points nothing printed survives: no element numbers, no loudness
//! plates and no trails. What is left is where the objects are and how loud
//! each one is drawn, which is what tells a glance that playback is moving.
use super::camera::Camera;
use super::figure::Figure;
use super::scene::{LevelDisplay, SceneInput, SceneObject};
use crate::head_tracking::Quaternion;

/// The thumbnail's side, in points.
pub const SIDE: f32 = 60.0;

/// A fixed ISO view framed for a square: the stage camera's zoom and orbit
/// belong to the stage and would crop or tilt a picture this small.
#[must_use]
pub fn camera() -> Camera {
    let mut camera = Camera::default();
    // The default height frames the room for a wide stage; a square needs
    // a little more height to keep the room's width in view.
    camera.zoom(THUMBNAIL_ZOOM_OUT);
    camera
}

/// How much more of the height this takes in than the stage's usual view.
#[must_use]
pub fn reach() -> f32 {
    camera().ortho_height() / Camera::default().ortho_height()
}

/// The same view with another reach, for the picture that grows into the stage.
#[must_use]
pub fn camera_reaching(reach: f32) -> Camera {
    Camera::default().reaching(reach)
}

/// Scroll units of zoom-out from the default view; see [`camera`].
const THUMBNAIL_ZOOM_OUT: f32 = 220.0;

/// What the thumbnail draws of a frame.
#[must_use]
pub fn input<'a>(
    objects: &'a [SceneObject<'a>],
    lfe_levels: &'a [f32],
    pose: Quaternion,
) -> SceneInput<'a> {
    SceneInput {
        objects,
        figure: Figure::from_pose(pose),
        has_lfe: !lfe_levels.is_empty(),
        lfe_count: lfe_levels.len(),
        show_element_numbers: false,
        levels: LevelDisplay::Colour { lfe_levels },
        hide_floor_marks: true,
        ..SceneInput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d::{mesh::MeshBuilder, scene};

    #[test]
    fn stationary_objects_and_each_lfe_change_colour_with_their_own_level() {
        let colours = |loudness, lfe: [f32; 2]| {
            let source = SceneObject {
                position: [0.7, 0., -0.6],
                active: true,
                gain: 1.,
                presence: 1.,
                loudness,
                ..Default::default()
            };
            let mut mesh = MeshBuilder::default();
            scene::build(
                &mut mesh,
                &camera(),
                eframe::egui::Vec2::splat(SIDE),
                input(&[source], &lfe, Quaternion::default()),
            );
            mesh.solid.iter().map(|v| v.colour).collect::<Vec<_>>()
        };
        let quiet = colours(0.01, [0.01; 2]);
        let changes = |other: Vec<_>| {
            quiet
                .iter()
                .zip(other)
                .enumerate()
                .filter_map(|(i, (before, after))| (*before != after).then_some(i))
                .collect::<Vec<_>>()
        };
        let blocks = [
            changes(colours(1., [0.01; 2])),
            changes(colours(0.01, [1., 0.01])),
            changes(colours(0.01, [0.01, 1.])),
        ];
        for (i, block) in blocks.iter().enumerate() {
            assert!(!block.is_empty());
            for other in &blocks[..i] {
                assert!(block.iter().all(|v| !other.contains(v)));
            }
        }
    }

    #[test]
    fn the_listener_faces_a_source_locked_directly_ahead() {
        let pose = Quaternion::from_euler([90., 20., -15.]);
        let ahead = pose.conjugate().rotate_listener([0., 0., -1.]);
        let scene = input(&[], &[], pose);
        let forward = scene.figure.head_axes()[2].map(|axis| -axis);
        for (axis, position) in forward.into_iter().zip(ahead) {
            assert!((axis - position).abs() < 1e-4);
        }
    }
}
