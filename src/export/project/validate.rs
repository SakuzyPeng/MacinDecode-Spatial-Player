//! Checks that can be made without opening the source or requesting a GPU.
use super::model::{CameraAction, Cue, HeadAction, Motion, View};
use crate::scene3d::params;
use std::collections::BTreeSet;

pub(super) fn timeline(events: &[Cue]) -> Result<(), String> {
    let mut previous = None;
    let mut written = BTreeSet::new();
    for (index, cue) in events.iter().enumerate() {
        let path = format!("timeline[{index}]");
        if previous.is_some_and(|t| cue.at < t) {
            return Err(format!("{path}.at: events must be in original song order"));
        }
        if previous != Some(cue.at) {
            written.clear();
            previous = Some(cue.at);
        }
        if cue.camera.is_none()
            && cue.head.is_none()
            && cue.binaural.is_none()
            && cue.scene.is_none()
        {
            return Err(format!("{path}: expected an action"));
        }
        let mut check = |name: &str, duration: Option<f64>, fields: &[(&'static str, bool)]| {
            if duration.is_some_and(|v| !(0.0..=6_000_000.).contains(&v)) {
                return Err(format!(
                    "{path}.{name}.duration: expected 0..6000000 seconds"
                ));
            }
            if !fields.iter().any(|(_, set)| *set) {
                return Err(format!("{path}.{name}: expected a target property"));
            }
            for &(field, set) in fields {
                if set && !written.insert(field) {
                    return Err(format!(
                        "{path}.{name}: {field} already specified at this time"
                    ));
                }
            }
            Ok(())
        };
        if let Some(c) = cue.camera {
            check(
                "camera",
                c.duration,
                &[
                    (
                        "camera.azimuth / yaw",
                        c.view.is_some()
                            || c.motion.is_some()
                            || c.azimuth.is_some()
                            || c.yaw.is_some(),
                    ),
                    (
                        "camera.elevation / pitch",
                        c.view.is_some()
                            || c.motion.is_some()
                            || c.elevation.is_some()
                            || c.pitch.is_some(),
                    ),
                    ("camera.roll", c.roll.is_some()),
                    ("camera.fov", c.fov.is_some()),
                    ("camera.height", c.height.is_some() || c.fit.is_some()),
                    ("camera.target", c.target.is_some()),
                ],
            )?;
            validate_camera(c).map_err(|e| format!("{path}.camera.{e}"))?;
        }
        if let Some(h) = cue.head {
            check(
                "head",
                h.duration,
                &[
                    ("head.yaw", h.yaw.is_some()),
                    ("head.pitch", h.pitch.is_some()),
                    ("head.roll", h.roll.is_some()),
                ],
            )?;
            validate_head(h, &path)?;
        }
        if let Some(a) = cue.binaural {
            check("binaural", a.duration, &[("binaural.follow", true)])?;
            if !(0.0..=1.0).contains(&a.follow) {
                return Err(format!("{path}.binaural.follow: expected 0..1"));
            }
        }
        if let Some(s) = cue.scene {
            check(
                "scene",
                s.duration,
                &[
                    ("room", s.room.is_some()),
                    ("posture", s.posture.is_some()),
                    ("lyrics", s.lyrics.is_some()),
                    ("subtitles", s.subtitles.is_some()),
                    ("cover", s.cover.is_some()),
                    ("labels", s.labels.is_some()),
                    ("trails", s.trails.is_some()),
                ],
            )?;
        }
    }
    Ok(())
}

fn validate_head(h: HeadAction, path: &str) -> Result<(), String> {
    if h.pitch.is_some_and(|n| !(-85.0..=85.0).contains(&n)) {
        return Err(format!("{path}.head.pitch: expected -85..85 degrees"));
    }
    for (field, angle) in [("yaw", h.yaw), ("roll", h.roll)] {
        if angle.is_some_and(|n| n.abs() > 360_000.) {
            return Err(format!(
                "{path}.head.{field}: angle outside ±360000 degrees"
            ));
        }
    }
    Ok(())
}

fn validate_camera(c: CameraAction) -> Result<(), &'static str> {
    let outside = c.azimuth.is_some() || c.elevation.is_some();
    let inside = c.yaw.is_some() || c.pitch.is_some() || c.roll.is_some();
    if (outside && (inside || c.view == Some(View::Listener)))
        || (inside && c.view.is_some_and(|v| v != View::Listener))
    {
        return Err("view: use azimuth/elevation outside and yaw/pitch/roll in listener view");
    }
    if c.period.is_some_and(|v| !(0.001..=6_000_000.).contains(&v)) {
        return Err("period: expected 0.001..6000000 seconds");
    }
    if c.period.is_some() && !matches!(c.motion, Some(Motion::Orbit | Motion::Sway)) {
        return Err("period: choose orbit or sway");
    }
    if (c.orbit_pitch.is_some() || c.clockwise.is_some()) && c.motion != Some(Motion::Orbit) {
        return Err("motion: clockwise and orbit_pitch require orbit");
    }
    if c.sway.is_some() && c.motion != Some(Motion::Sway) {
        return Err("sway: requires sway motion");
    }
    if c.motion == Some(Motion::Pan)
        && !(outside
            || inside
            || c.view.is_some()
            || c.target.is_some()
            || c.height.is_some()
            || c.fit.is_some()
            || c.fov.is_some())
    {
        return Err("motion: pan needs a destination");
    }
    if c.fit == Some(true) && c.height.is_some() {
        return Err("fit: cannot combine fit: true with an explicit height");
    }
    if c.fit == Some(true) && (inside || c.view == Some(View::Listener)) {
        return Err("fit: requires an exterior view");
    }
    if c.fov.is_some_and(|x| {
        !(params::MIN_LISTENER_FIELD_DEGREES..=params::MAX_LISTENER_FIELD_DEGREES).contains(&x)
    }) {
        return Err("fov: expected 45..115 degrees");
    }
    if c.height
        .is_some_and(|x| !(params::MIN_ORTHO_HEIGHT..=params::MAX_ORTHO_HEIGHT).contains(&x))
    {
        return Err("height: expected 0.35..6");
    }
    if c.target
        .is_some_and(|p| p.iter().any(|x| x.abs() > params::MAX_PAN))
    {
        return Err("target: coordinates must be within [-2, 2]");
    }
    for (name, angle, limit) in [
        (
            "elevation: expected -89..89",
            c.elevation,
            params::MAX_ELEVATION_DEGREES,
        ),
        (
            "pitch: expected -85..85",
            c.pitch,
            params::MAX_LISTENER_PITCH_DEGREES,
        ),
        (
            "orbit_pitch: expected -89..89",
            c.orbit_pitch,
            params::MAX_ELEVATION_DEGREES,
        ),
        (
            "azimuth: angle outside ±360000 degrees",
            c.azimuth,
            360_000.,
        ),
        ("yaw: angle outside ±360000 degrees", c.yaw, 360_000.),
        ("roll: angle outside ±360000 degrees", c.roll, 360_000.),
    ] {
        if angle.is_some_and(|n| n.abs() > limit) {
            return Err(name);
        }
    }
    if c.sway.is_some_and(|[x, y]| x.abs() > 360. || y.abs() > 89.) {
        return Err("sway: maximum amplitude is [360, 89] degrees");
    }
    Ok(())
}
