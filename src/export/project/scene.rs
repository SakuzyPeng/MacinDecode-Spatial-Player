//! Visual state only. A room appearing or a listener sitting down never
//! changes the acoustic session. No part of this clock reads an Instant.
use super::{
    Resolved,
    model::{Cover, Easing, Posture, SceneAction},
    settings,
    timeline::{Blend, Switch, Track, Transition},
};
use crate::{
    lyrics::{
        Assets, Style,
        layout::{ArtMix, Pose},
    },
    scene3d::{params, switch::Stages},
};

impl Blend for Pose {
    fn blend(self, b: Self, t: f32) -> Self {
        Self {
            shown: self.shown.blend(b.shown, t),
            physical: self.physical.blend(b.physical, t),
            page: self.page.blend(b.page, t),
            full: self.full.blend(b.full, t),
            outside: self.outside.blend(b.outside, t),
        }
    }
}

impl Blend for ArtMix {
    fn blend(self, b: Self, t: f32) -> Self {
        Self {
            wall: self.wall.blend(b.wall, t),
            layout: self.layout.blend(b.layout, t),
            badge: self.badge.blend(b.badge, t),
        }
    }
}

struct Display {
    style: Style,
    badge: bool,
}
impl Display {
    fn apply(&mut self, s: SceneAction) {
        if let Some(placement) = s.cover {
            self.badge = placement == Cover::Badge;
            settings::placement(&mut self.style, placement);
        }
        if let Some(mode) = s.lyrics {
            self.style.mode = settings::layout(mode);
        }
    }
    fn state(&self, assets: &Assets) -> (Style, Pose, ArtMix) {
        let style = self.style.for_assets(Some(assets));
        let wall = style.album_wall();
        let on_display = style.cover_on_stage();
        let art = ArtMix {
            wall: f32::from(wall),
            layout: f32::from(!wall && on_display),
            badge: f32::from(self.badge && !on_display && assets.art.is_some()),
        };
        (style, Pose::of(style), art)
    }
}

// Two weights let the automatic seat continue to track the moving room
// while a manual override fades in or out.
fn seat(posture: Posture) -> [f32; 2] {
    match posture {
        Posture::Auto => [1., 0.],
        Posture::Standing => [0., 0.],
        Posture::Seated => [0., 1.],
    }
}

pub(super) struct ScenePath {
    room: Track<f32>,
    posture: Track<[f32; 2]>,
    style: Switch<Style>,
    pose: Track<Pose>,
    art: Track<ArtMix>,
}

impl ScenePath {
    pub fn compile(job: &Resolved, rate: u32, assets: &Assets) -> Self {
        let mut display = Display {
            style: job.video.lyrics,
            badge: job.video.cover_badge,
        };
        let (style, mut pose, mut art) = display.state(assets);
        let mut path = Self {
            room: Track::new(f32::from(job.video.room)),
            posture: Track::new(seat(job.scene.posture.unwrap_or(Posture::Auto))),
            style: Switch::new(style),
            pose: Track::new(pose),
            art: Track::new(art),
        };
        for cue in &job.cues {
            let Some(action) = cue.scene else {
                continue;
            };
            let at = cue.at.sample(rate);
            let transition = |duration: f64, ease: Easing| {
                Transition::new(
                    at,
                    rate,
                    action.duration,
                    action.easing.or(Some(ease)),
                    duration,
                )
            };
            if let Some(on) = action.room {
                path.room.set(
                    transition(f64::from(params::ROOM_SWITCH_SECONDS), Easing::Linear),
                    f32::from(on),
                );
            }
            if let Some(value) = action.posture {
                path.posture.set(
                    transition(f64::from(Stages::SEATING_SECONDS), Easing::Linear),
                    seat(value),
                );
            }
            if action.lyrics.is_some() || action.cover.is_some() {
                display.apply(action);
                let (style, next_pose, next_art) = display.state(assets);
                let t = transition(0.62, Easing::Smootherstep);
                path.style.set(at, style);
                if pose != next_pose {
                    path.pose.set(t, next_pose);
                    pose = next_pose;
                }
                if art != next_art {
                    path.art.set(t, next_art);
                    art = next_art;
                }
            }
        }
        path
    }

    pub fn room(&self, sample: u64) -> f32 {
        self.room.value(sample)
    }
    pub fn stages(&self, sample: u64) -> Stages {
        let [auto, seated] = self.posture.value(sample);
        Stages::for_project(self.room(sample), auto, seated)
    }
    pub fn display(&self, sample: u64) -> (Style, Pose, ArtMix) {
        let mut style = self.style.value(sample);
        let art = self.art.value(sample);
        // Keep drawing an outgoing mount through the last partial frame.
        style.cover = art.layout > 0. || art.wall > 0.;
        style.page_cover = Some(art.layout > 0.);
        style.wall_cover = art.wall > 0.;
        style.screen_cover = art.layout > 0.;
        (style, self.pose.value(sample), art)
    }
}
