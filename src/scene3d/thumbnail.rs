//! The playback bar's live stage thumbnail (`docs/LIBRARY_PLAN.md`, the
//! playback bar's left zone): the room, the listener and the objects at a
//! fixed ISO view, read from the scene-view mirror the stage reads, never
//! from the FIFO.
//!
//! At 60 points nothing printed survives: no element numbers, no loudness
//! plates and no trails. What is left is where the objects are and how loud
//! each one is drawn, which is what tells a glance that playback is moving.
use super::camera::Camera;
use super::scene::{SceneInput, SceneObject};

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

/// Scroll units of zoom-out from the default view; see [`camera`].
const THUMBNAIL_ZOOM_OUT: f32 = 220.0;

/// What the thumbnail draws of a frame.
#[must_use]
pub fn input<'a>(
    objects: &'a [SceneObject<'a>],
    has_lfe: bool,
    lfe_count: usize,
) -> SceneInput<'a> {
    SceneInput {
        objects,
        has_lfe,
        lfe_count,
        show_element_numbers: false,
        show_loudness: false,
        hide_floor_marks: true,
        ..SceneInput::default()
    }
}
