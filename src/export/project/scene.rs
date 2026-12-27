//! Visual state only. A room appearing or a listener sitting down never
//! changes the acoustic session. No part of this clock reads an Instant.
use super::{
    Resolved,
    model::{Cover, Easing, Layout, Posture},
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
    fn apply(&mut self, cover: Option<Cover>, lyrics: Option<Layout>) {
        if let Some(placement) = cover {
            self.badge = placement == Cover::Badge;
            settings::placement(&mut self.style, placement);
        }
        if let Some(mode) = lyrics {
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
    subtitles: Track<f32>,
    subtitles_style: Style,
    subtitles_offset: i32,
    has_lyrics: bool,
}

fn check_subtitles_slot(
    style: Style,
    subtitles_on: bool,
    assets: &Assets,
    cue: Option<usize>,
) -> Result<(), String> {
    if subtitles_on && assets.lyrics.is_some() && style.mode == crate::lyrics::Mode::Subtitles {
        let where_at = cue.map_or_else(
            || "scene.subtitles".to_owned(),
            |i| format!("timeline[{i}].scene"),
        );
        return Err(format!(
            "{where_at}: cannot show source.subtitles while scene.lyrics is also subtitles; use screen, wall, page or off for scene.lyrics, or turn scene.subtitles off"
        ));
    }
    Ok(())
}

impl ScenePath {
    pub fn compile(job: &Resolved, rate: u32, assets: &Assets) -> Result<Self, String> {
        let mut display = Display {
            style: job.video.lyrics,
            badge: job.video.cover_badge,
        };
        let (mut style, mut pose, mut art) = display.state(assets);
        let mut sub_on = job.source.subtitles.is_some() && job.scene.subtitles.unwrap_or(true);
        if job.cues.first().is_none_or(|cue| cue.at.0 != 0) {
            check_subtitles_slot(style, sub_on, assets, None)?;
        }
        let mut subtitles_style = job.video.lyrics;
        subtitles_style.mode = crate::lyrics::Mode::Subtitles;
        subtitles_style.cover = false;
        subtitles_style.page_cover = None;
        subtitles_style.wall_cover = false;
        subtitles_style.screen_cover = false;
        if let Some(effect) = job.scene.subtitles_effect {
            subtitles_style.effect = settings::effect(effect);
        }
        let mut path = Self {
            room: Track::new(f32::from(job.video.room)),
            posture: Track::new(seat(job.scene.posture.unwrap_or(Posture::Auto))),
            style: Switch::new(style),
            pose: Track::new(pose),
            art: Track::new(art),
            subtitles: Track::new(f32::from(sub_on)),
            subtitles_style,
            subtitles_offset: job.source.subtitles_offset_ms.unwrap_or(0),
            has_lyrics: assets.lyrics.is_some(),
        };
        let mut offset = 0;
        for group in job.cues.chunk_by(|a, b| a.at == b.at) {
            let at = group[0].at.sample(rate);
            let mut lyrics = None;
            let mut cover = None;
            let mut slot_cue = None;
            for (index, cue) in group.iter().enumerate() {
                let Some(action) = cue.scene else { continue };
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
                let t = transition(0.62, Easing::Smootherstep);
                if let Some(mode) = action.lyrics {
                    lyrics = Some((mode, t));
                }
                if let Some(placement) = action.cover {
                    cover = Some((placement, t));
                }
                if let Some(on) = action.subtitles {
                    let next = on && job.source.subtitles.is_some();
                    if sub_on != next {
                        path.subtitles.set(t, f32::from(next));
                        sub_on = next;
                    }
                }
                if action.lyrics.is_some() || action.cover.is_some() || action.subtitles.is_some() {
                    slot_cue = Some(offset + index);
                }
            }
            offset += group.len();
            // A cover can change the default layout. Resolve both properties
            // together so an explicit layout wins in either order.
            if let Some(t) = lyrics.map(|(_, t)| t).or_else(|| cover.map(|(_, t)| t)) {
                display.apply(cover.map(|(v, _)| v), lyrics.map(|(v, _)| v));
                let (next_style, next_pose, next_art) = display.state(assets);
                style = next_style;
                path.style.set(at, style);
                if pose != next_pose {
                    path.pose.set(t, next_pose);
                    pose = next_pose;
                }
                if art != next_art {
                    path.art.set(cover.map_or(t, |(_, t)| t), next_art);
                    art = next_art;
                }
            }
            // Only the completed handoff owns the bottom slot at this sample.
            check_subtitles_slot(style, sub_on, assets, slot_cue)?;
        }
        Ok(path)
    }

    pub fn subtitles_shown(&self, sample: u64) -> f32 {
        self.subtitles.value(sample)
    }
    pub fn subtitles_style(&self) -> Style {
        self.subtitles_style
    }
    pub fn subtitles_offset(&self) -> i32 {
        self.subtitles_offset
    }

    /// Active 3D scene viewport aspect ratio after reserving space for bottom
    /// subtitles or a floating display.
    pub fn scene_aspect(&self, sample: u64, stage_aspect: f32) -> f32 {
        let (_, pose, _) = self.display(sample);
        let main_card = pose.subtitle() * f32::from(self.has_lyrics);
        let mut uv = crate::lyrics::layout::scene_uv_for_video(pose, main_card, stage_aspect);
        let sub_shown = (self.subtitles_shown(sample) * (1. - pose.page)).clamp(0., 1.);
        if sub_shown > 0. {
            let sub_pose = Pose {
                shown: sub_shown,
                physical: 0.,
                page: 0.,
                full: 0.,
                outside: 0.,
            };
            let sub_uv =
                crate::lyrics::layout::scene_uv_for_video(sub_pose, sub_shown, stage_aspect);
            uv.max.y = uv.max.y.min(sub_uv.max.y);
        }
        let w = uv.width().max(0.1);
        let h = uv.height().max(0.1);
        stage_aspect * (w / h)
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
