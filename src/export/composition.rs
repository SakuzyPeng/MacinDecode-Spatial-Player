#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bounded meter counts and screen coordinates are drawn in egui points; timecode rounds to a display frame"
)]
use super::config::Config;
use crate::lyrics::{
    Assets, Mode, Style,
    layout::{ArtMix, Frame, Pose, rect as area},
    milliseconds,
};
use crate::scene3d::screen::{self, Board};
use crate::{
    app::{MeterReadout, listener_view, meter_paint},
    backend::offline::{Picture, Timeline},
    head_tracking::Quaternion,
    scene_view::{LFE_METER_SLOT, SceneViewFrame},
    scene3d::{
        camera::Camera,
        figure::Figure,
        gpu::SceneCallback,
        mesh::MeshBuilder,
        room::RoomView,
        scene::{self, SceneInput, SceneObject},
        skin::Skin,
        switch::{InRoom, Stages},
    },
    theme,
};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, pos2, vec2};
use std::sync::Arc;

/// Master views label objects by original track ID across all preview layers.
#[derive(Clone)]
pub struct MasterView {
    pub compact_palette: Option<std::collections::BTreeMap<u64, Color32>>,
}

#[derive(Clone, Default)]
pub struct Stage {
    #[cfg(feature = "master-export")]
    pub(crate) program: Option<Arc<super::project::Program>>,
    pub master: Option<MasterView>,
    pub assets: Option<Arc<Assets>>,
    #[cfg(feature = "master-export")]
    pub subtitles: Option<Arc<Assets>>,
    pub title: String,
    pub camera: Camera,
    pub figure: Figure,
    pub seated: bool,
    pub fade_silent: bool,
    pub skin: Option<Arc<Skin>>,
    pub room: Option<RoomView>,
    /// Show the virtual speakers that play the objects, as the player does.
    pub speakers: bool,
}
impl Stage {
    pub fn has_lyrics(&self) -> bool {
        self.assets.as_ref().is_some_and(|a| a.lyrics.is_some())
    }
    pub fn lyric_style(&self, settings: &Config) -> Style {
        settings.lyrics.for_assets(self.assets.as_deref())
    }
    /// A full-page lyric or album replaces the camera but keeps its settings.
    pub(super) fn listener_visible(&self, settings: &Config) -> bool {
        self.camera.is_listener() && self.lyric_style(settings).mode != Mode::Page
    }
}

pub struct Composition<'a> {
    pub settings: &'a Config,
    pub stage: &'a Stage,
    pub frame: &'a Picture,
    pub timeline: Timeline,
    pub index: u64,
}
impl Composition<'_> {
    pub(super) fn seconds(&self) -> f64 {
        self.index as f64 / f64::from(self.timeline.fps)
    }

    fn source_seconds(&self) -> f64 {
        self.timeline.sample(self.index) as f64 / f64::from(self.timeline.rate)
    }

    fn display(&self) -> (Style, Pose, Option<ArtMix>) {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            let (style, pose, art) = p.display(at);
            return (style, pose, Some(art));
        }
        let style = self.stage.lyric_style(self.settings);
        (style, Pose::of(style), None)
    }

    fn page(&self) -> bool {
        self.display().1.page >= 1.
    }

    fn room_progress(&self) -> f32 {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return p.room(at);
        }
        f32::from(self.settings.room)
    }
    fn inside<'a>(&self, view: &'a RoomView) -> InRoom<'a> {
        InRoom {
            view,
            progress: self.room_progress(),
        }
    }
    fn stages(&self, room: Option<InRoom<'_>>) -> Stages {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return p.stages(at);
        }
        Stages::at(room.map_or(0., |r| r.progress)).with_seating(f32::from(self.stage.seated))
    }
    #[cfg(feature = "master-export")]
    fn subtitle_layer(&self, stage: Rect, page: f32) -> Option<Frame> {
        let assets = self.stage.subtitles.as_ref()?;
        let (p, at) = self.program()?;
        let shown = (p.subtitles_shown(at) * (1. - page)).clamp(0., 1.);
        if shown <= 0. {
            return None;
        }
        let t = self.timeline;
        let offset = p.subtitles_offset();
        let clock = [t.sample(self.index), 0].map(|sample| {
            assets
                .lyrics
                .as_ref()
                .map_or(0, |doc| doc.clock(milliseconds(sample, t.rate), offset))
        });
        let pose = Pose {
            shown,
            physical: 0.,
            page: 0.,
            full: 0.,
            outside: 0.,
        };
        let aspect = stage.aspect_ratio();
        let mut frame = Frame::sample(
            assets.clone(),
            p.subtitles_style(),
            pose,
            clock,
            0,
            aspect,
            None,
        );
        if frame.video_card.is_none() {
            let dx = 0.018 / aspect.max(1.);
            frame.video_card = Some(area(dx, 0., 1. - 2. * dx, 1.));
        }
        if self.settings.hdr {
            frame.lights = self
                .settings
                .levels
                .resolve(self.settings.peak)
                .lyric_lights()
                .0;
        }
        Some(frame)
    }

    #[cfg(not(feature = "master-export"))]
    #[allow(
        clippy::unused_self,
        reason = "matches the master-export method signature"
    )]
    fn subtitle_layer(&self, _stage: Rect, _page: f32) -> Option<Frame> {
        None
    }

    /// Project animations and lyrics share the source clock. The GUI and
    /// legacy master commands keep their original clip-relative motion.
    fn layers(&self, stage: Rect) -> (Camera, Option<Board>, Option<Frame>, Option<Frame>) {
        let room = self.room();
        let (camera, _) = screen::place(
            self.camera(),
            room.as_ref().map(|r| self.inside(r)),
            None,
            0,
        );
        let (style, pose, art) = self.display();
        let subtitles = self.subtitle_layer(stage, pose.page);
        let Some(assets) = self.stage.assets.as_ref() else {
            return (camera, None, None, subtitles);
        };
        let c = self.settings;
        let badge = art.map_or_else(
            || {
                c.cover_badge
                    && !style.mode.full()
                    && !style.cover_on_stage()
                    && assets.art.is_some()
            },
            |mix| mix.badge > 0.,
        );
        if pose.shown <= 0. && !badge {
            return (camera, None, None, subtitles);
        }
        // Video frames can fall between samples. Use the actual trim sample
        // for every frame, including when the start is just before a cue.
        let t = self.timeline;
        // A project clip may start part way through a line change. Keep
        // the outgoing row on the same clock as a render from song start.
        let origin = t.start;
        #[cfg(feature = "master-export")]
        let origin = if self.stage.program.is_some() {
            0
        } else {
            origin
        };
        let clock = [t.sample(self.index), origin].map(|sample| {
            assets.lyrics.as_ref().map_or(0, |doc| {
                doc.clock(milliseconds(sample, t.rate), c.lyric_offset)
            })
        });
        let mut layer = Frame::sample(
            assets.clone(),
            style,
            pose,
            clock,
            c.lyric_page,
            stage.aspect_ratio(),
            None,
        );
        if let Some(sub) = &subtitles {
            layer.scene_uv.max.y = layer.scene_uv.max.y.min(sub.scene_uv.max.y);
        }
        if let Some(mix) = art {
            layer.art_mix = Some(mix);
            if mix.layout > 0. && mix.layout < 1. {
                layer.arrange(c.lyric_page);
            }
        }
        let (camera, board) = screen::place(
            camera,
            room.as_ref().map(|r| self.inside(r)),
            Some(&mut layer),
            c.lyric_page,
        );
        if c.hdr {
            layer.lights = c.levels.resolve(c.peak).lyric_lights().0;
        }
        if badge {
            let edge = stage.width().min(stage.height());
            let w = edge / stage.width();
            let h = edge / stage.height();
            layer.add_badge(area(0.022 * w, 0.022 * h, 0.133 * w, 0.133 * h));
        }
        (camera, board, Some(layer), subtitles)
    }
    fn scale(rect: Rect) -> f32 {
        rect.width().min(rect.height()) / 540.0
    }
    pub fn stage_rect(&self, rect: Rect) -> Rect {
        let mut stage = rect;
        if self.settings.meters && !self.page() {
            if self.settings.right {
                stage.max.x -= meter_paint::BANK_WIDTH * Self::bank_scale(rect);
            } else {
                stage.max.y -= 62.0 * Self::scale(rect);
            }
        }
        stage
    }
    #[cfg(feature = "master-export")]
    fn program(&self) -> Option<(&super::project::Program, u64)> {
        self.stage
            .program
            .as_deref()
            .map(|p| (p, self.timeline.sample(self.index)))
    }
    fn labels(&self) -> bool {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return p.labels(at);
        }
        self.settings.labels
    }
    fn trails(&self) -> bool {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return p.trails(at);
        }
        self.settings.trails
    }
    fn figure(&self) -> Figure {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return Figure::from_pose(p.head(at));
        }
        self.stage.figure
    }
    fn camera(&self) -> Camera {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return p.camera(at);
        }
        self.settings.camera(
            self.stage.camera,
            self.seconds(),
            self.timeline.motion_duration(),
        )
    }
    fn room(&self) -> Option<RoomView> {
        let mut room = self
            .stage
            .room
            .clone()
            .filter(|_| self.room_progress() > 0.)?;
        if let Some(pose) = self.head() {
            room.turn_with(pose);
        }
        Some(room)
    }
    /// Projects give the physical listener a separate orientation track.
    fn head(&self) -> Option<Quaternion> {
        #[cfg(feature = "master-export")]
        if let Some((p, at)) = self.program() {
            return Some(p.head(at));
        }
        self.camera().listener_pose().map(Quaternion::from_euler)
    }
    /// The scene with whatever is locked to the head where the head has it. A
    /// room does that itself via its placement transform.
    fn scene(&self, room: bool) -> SceneViewFrame {
        self.scene_in_world(&self.frame.scene, room)
    }
    fn scene_in_world(&self, frame: &SceneViewFrame, room: bool) -> SceneViewFrame {
        // On speakers no object follows the head.
        let locks = |view: &RoomView| view.follows_head(true);
        let turns = !room && self.stage.room.as_ref().is_none_or(locks);
        match self.head() {
            Some(pose) if turns => frame.in_world_space(pose),
            _ => *frame,
        }
    }
    fn bank_scale(rect: Rect) -> f32 {
        Self::scale(rect).min(rect.width() * 0.4 / meter_paint::BANK_WIDTH)
    }
    fn levels(&self) -> &[f32] {
        self.frame.meters.levels(self.settings.readout)
    }
    fn object<'a>(&self, f: &'a SceneViewFrame, levels: &[f32], slot: usize) -> SceneObject<'a> {
        let o = &f.objects()[slot];
        SceneObject {
            channel_label: o.channel_label,
            display_number: if self.stage.master.is_some() {
                o.element_id
            } else {
                slot as u64 + 1
            },
            element_id: o.element_id,
            position: o.position,
            active: o.active,
            gain: o.gain,
            loudness: levels[slot],
            presence: 1.0,
            head_locked: o.tracking.head_locked(),
            screen_reference: o.screen_reference,
            trail: if self.trails() { f.trail(slot) } else { &[] },
            trail_jumps: f.trail_jumps(slot),
            trail_loudness: if self.settings.readout == MeterReadout::Momentary {
                f.trail_momentary(slot)
            } else {
                f.trail_loudness(slot)
            },
            lfe_slot: None,
        }
    }
    /// The scene, the listener plan and the dB labels must agree on the
    /// coordinates, track numbers and silent bed channels of every group.
    fn additional(&self, room: bool) -> Vec<(SceneViewFrame, &crate::app::ObjectMeters)> {
        self.frame
            .additional
            .iter()
            .map(|(group, meters)| (self.scene_in_world(group, room), meters))
            .collect()
    }
    fn objects<'a>(
        &self,
        frame: &'a SceneViewFrame,
        extra: &'a [(SceneViewFrame, &crate::app::ObjectMeters)],
        annotations: bool,
    ) -> Vec<SceneObject<'a>> {
        let palette = self
            .stage
            .master
            .as_ref()
            .and_then(|m| m.compact_palette.as_ref());
        std::iter::once((frame, &self.frame.meters))
            .chain(extra.iter().map(|(scene, meters)| (scene, *meters)))
            .flat_map(|(scene, meters)| {
                let levels = meters.levels(self.settings.readout);
                (0..scene.objects().len()).map(move |i| {
                    let mut object = self.object(scene, levels, i);
                    if annotations {
                        object.presence =
                            meters.drawn_presence(i, self.stage.fade_silent, self.settings.readout);
                    }
                    object
                })
            })
            .filter(|o| palette.is_none_or(|p| p.contains_key(&o.element_id)))
            .collect()
    }
    pub fn geometry(&self, rect: Rect, mesh: &mut MeshBuilder) -> SceneCallback {
        let stage = self.stage_rect(rect);
        let (camera, board, layer, subtitles) = self.layers(stage);
        let scene_rect = layer
            .as_ref()
            .or(subtitles.as_ref())
            .map_or(stage, |f| f.scene_rect(stage));
        if self.page() {
            mesh.clear();
            return SceneCallback::new(mesh, camera.view_projection(stage.aspect_ratio()))
                .with_lyrics(layer)
                .with_subtitles(subtitles);
        }
        let room = self.room();
        let frame = self.scene(room.is_some());
        let extra = self.additional(room.is_some());
        let objects = self.objects(&frame, &extra, false);
        let lfes = self.frame.scene.lfes().count();
        let inside = room.as_ref().map(|r| self.inside(r));
        scene::build_with_stages(
            mesh,
            &camera,
            scene_rect.size() / Self::scale(rect),
            SceneInput {
                board,
                hide_objects: layer.as_ref().is_some_and(|f| f.style.hides_objects()),
                objects: &objects,
                show_element_numbers: self.labels(),
                levels: self
                    .stage
                    .master
                    .as_ref()
                    .and_then(|master| master.compact_palette.as_ref())
                    .map_or(
                        scene::LevelDisplay::Footprints,
                        scene::LevelDisplay::Compact,
                    ),
                hide_floor_marks: !self.trails(),
                has_lfe: lfes > 0,
                lfe_count: lfes,
                lfe_channel_labels: self.frame.lfe_channel_labels,
                figure: self.figure(),
                seating: f32::from(self.stage.seated),
                skin: self.stage.skin.as_deref(),
                room: inside,
            },
            self.stages(inside),
        );
        SceneCallback::new(mesh, camera.view_projection(scene_rect.aspect_ratio()))
            .with_lyrics(layer)
            .with_subtitles(subtitles)
    }
    fn db(&self, level: f32) -> String {
        if level < 0.00001 {
            return "−∞".into();
        }
        let offset = if self.settings.readout == MeterReadout::Momentary {
            -0.691
        } else {
            0.0
        };
        format!("{:.1}", 20.0 * level.log10() + offset)
    }
    /// Paint the 2D layer. `peak` receives each meter tip's rect, its
    /// [`scene::highlight`] and its fill colour, for the HDR export to light.
    pub fn overlay(&self, painter: &Painter, rect: Rect, peak: impl FnMut(Rect, f32, Color32)) {
        if self.page() {
            return;
        }
        let scale = Self::scale(rect);
        let stage = self.stage_rect(rect);
        let stage_painter = painter.with_clip_rect(stage);
        let mono = FontId::monospace(10.5 * scale);
        let (camera, _, layer, subtitles) = self.layers(stage);
        let scene_rect = layer
            .as_ref()
            .or(subtitles.as_ref())
            .map_or(stage, |f| f.scene_rect(stage));
        if !layer.as_ref().is_some_and(|f| f.style.hides_objects()) {
            let protected = layer.as_ref().and_then(|f| f.protected(stage));
            self.annotate(&stage_painter, &camera, scene_rect, scale, protected);
        }
        if self.settings.hud {
            let left = layer
                .as_ref()
                .and_then(|f| f.badge)
                .map_or(0., |r| r.right() * stage.width());
            let bounds = Rect::from_min_max(stage.min, stage.max - vec2(102. * scale, 0.));
            stage_painter.with_clip_rect(bounds).text(
                stage.min + vec2(12., 10.) * scale + vec2(left, 0.),
                Align2::LEFT_TOP,
                &self.stage.title,
                FontId::proportional(15. * scale),
                theme::INK,
            );
            stage_painter.text(
                stage.right_top() + vec2(-12., 10.) * scale,
                Align2::RIGHT_TOP,
                timecode(self.source_seconds(), self.timeline.fps),
                mono.clone(),
                theme::TEXT,
            );
        }
        if self.settings.meters {
            if self.settings.right {
                self.right_meters(painter, rect, peak);
            } else {
                self.bottom_meters(painter, rect, scale, &mono, peak);
            }
        }
    }
    /// What the picture says about the objects in it: their levels, and in the
    /// listener's view where the others are.
    fn annotate(
        &self,
        painter: &Painter,
        camera: &Camera,
        scene: Rect,
        scale: f32,
        protected: Option<(Rect, f32)>,
    ) {
        let named = self.labels() && self.settings.db;
        let planned = self.settings.plan && camera.is_listener();
        if !named && !planned {
            return;
        }
        let room = self.room();
        let room = room.as_ref().map(|r| self.inside(r));
        let frame = self.scene(room.is_some());
        let presence = |slot| {
            self.frame
                .meters
                .drawn_presence(slot, self.stage.fade_silent, self.settings.readout)
        };
        let extra = self.additional(room.is_some());
        let mut objects = self.objects(&frame, &extra, true);
        let points = Rect::from_min_size(egui::Pos2::ZERO, scene.size() / scale);
        if planned && let Some(side) = listener_view::plan_side(points) {
            let corner = scene.shrink(12. * scale);
            let side = side * scale;
            listener_view::plan(painter, corner, side, camera, scene, &objects, room, scale);
        }
        if !named {
            return;
        }
        let lfes = frame.lfes().count();
        objects.extend(frame.lfes().enumerate().map(|(i, lfe)| {
            let slot = LFE_METER_SLOT + i;
            SceneObject {
                lfe_slot: Some((i, lfes)),
                active: lfe.active,
                gain: lfe.gain,
                loudness: self.levels()[slot],
                presence: presence(slot),
                ..Default::default()
            }
        }));
        meter_paint::nameplates(
            painter,
            camera,
            scene,
            &objects,
            room,
            self.settings.readout,
            scale,
            protected,
        );
    }
    fn right_meters(
        &self,
        painter: &Painter,
        rect: Rect,
        mut highlight: impl FnMut(Rect, f32, Color32),
    ) {
        let scale = Self::bank_scale(rect);
        let bank = Rect::from_min_max(self.stage_rect(rect).right_top(), rect.max);
        let painter = painter.with_clip_rect(bank);
        painter.rect(
            bank,
            0.,
            theme::SURFACE,
            egui::Stroke::new(scale, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        let inner = bank.shrink(18. * scale);
        let readout = self.settings.readout;
        let header = Rect::from_min_size(inner.min, vec2(inner.width(), 28. * scale));
        let small = FontId::proportional(10. * scale);
        painter.text(
            header.left_center(),
            Align2::LEFT_CENTER,
            "METER BANK",
            small.clone(),
            theme::MUTED,
        );
        let unit = Rect::from_min_max(pos2(header.right() - 58. * scale, header.top()), header.max);
        painter.rect(
            unit,
            0.,
            theme::SURFACE,
            egui::Stroke::new(scale, theme::BORDER),
            egui::StrokeKind::Inside,
        );
        painter.text(
            unit.center(),
            Align2::CENTER_CENTER,
            readout.unit(),
            small.clone(),
            theme::TEXT,
        );
        painter.text(
            pos2(inner.left(), header.bottom() + 9. * scale),
            Align2::LEFT_TOP,
            meter_paint::LEGEND,
            small.clone(),
            theme::MUTED,
        );
        let first = header.bottom() + 40. * scale;
        let lfes: Vec<_> = self.frame.scene.lfes().collect();
        let objects = self.frame.scene.objects();
        let hidden = self.frame.scene.hidden_objects();
        let count = objects.len() + lfes.len() + usize::from(hidden > 0);
        let pitch = ((inner.bottom() - first) / count.max(1) as f32).min(27. * scale);
        let row_scale = scale.min(pitch / meter_paint::ROW_HEIGHT);
        let rows = meter_paint::bank_rows(objects, &lfes, self.frame.lfe_channel_labels);
        let style = meter_paint::MeterPainter::for_bank(&painter, row_scale, &rows);
        for (i, (slot, label, object)) in rows.into_iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(inner.left(), first + i as f32 * pitch),
                vec2(inner.width(), meter_paint::ROW_HEIGHT * row_scale),
            );
            let reading = self.frame.meters.bank_row(slot, readout);
            let fill = style.row(&painter, row, &label, &object, reading, readout);
            if fill.width() > 0. {
                let tip = Rect::from_min_max(
                    pos2((fill.right() - 2. * row_scale).max(fill.left()), fill.top()),
                    fill.max,
                );
                highlight(tip, scene::highlight(reading.0), theme::ACCENT);
            }
        }
        if hidden > 0 {
            painter.text(
                pos2(inner.left(), first + (count - 1) as f32 * pitch),
                Align2::LEFT_TOP,
                format!("+{hidden} beyond the view limit"),
                small,
                theme::MUTED,
            );
        }
    }

    fn bottom_meters(
        &self,
        painter: &Painter,
        rect: Rect,
        scale: f32,
        mono: &FontId,
        mut peak: impl FnMut(Rect, f32, Color32),
    ) {
        let stage = self.stage_rect(rect);
        let slots = self
            .frame
            .scene
            .objects()
            .iter()
            .enumerate()
            .map(|(i, obj)| (i, meter_paint::object_label(i, obj)))
            .chain(self.frame.scene.lfes().enumerate().map(|(i, _)| {
                (
                    LFE_METER_SLOT + i,
                    meter_paint::lfe_label(i, self.frame.lfe_channel_labels[i], false),
                )
            }))
            .collect::<Vec<_>>();
        let bank = Rect::from_min_max(stage.left_bottom(), rect.max);
        painter.rect_filled(bank, 0.0, theme::SURFACE);
        let bank = bank.shrink(5. * scale);
        painter.text(
            bank.min,
            Align2::LEFT_TOP,
            if self.settings.readout == MeterReadout::Momentary {
                "LUFS-M"
            } else {
                "Fast · dBFS"
            },
            mono.clone(),
            theme::MUTED,
        );
        let unit = bank.width() / slots.len().max(1) as f32;
        let width = (unit - 2. * scale).max(1.);
        let widest =
            meter_paint::widest_label(painter, mono, slots.iter().map(|(_, label)| label.as_str()));
        let label_font = FontId::monospace(mono.size * (width / widest.max(1.)).min(1.));
        for (j, (slot, label)) in slots.into_iter().enumerate() {
            let at = bank.min + vec2(j as f32 * unit, 15. * scale);
            let level = self.levels()[slot];
            let height = 6. * scale;
            let track = Rect::from_min_size(at + vec2(0., 12. * scale), vec2(width, height));
            let label_rect =
                painter.text(at, Align2::LEFT_TOP, label, label_font.clone(), theme::INK);
            if width > 44. * scale {
                let value = painter.layout_no_wrap(self.db(level), mono.clone(), theme::MUTED);
                let left = at.x + width - value.size().x;
                if left >= label_rect.right() + 2. * scale {
                    painter.galley(pos2(left, at.y), value, theme::MUTED);
                }
            }
            painter.rect_filled(track, 0.0, theme::HOVER);
            let f = (1. + 20. * level.max(1e-6).log10() / 60.).clamp(0., 1.);
            let fill =
                Rect::from_min_size(track.min, egui::vec2(track.width() * f, track.height()));
            let colour = if level >= 1. {
                theme::WARNING
            } else {
                theme::ACCENT
            };
            if fill.width() > 0. && level > 0. {
                let tip = Rect::from_min_max(
                    pos2((fill.right() - 2. * scale).max(fill.left()), fill.top()),
                    fill.max,
                );
                peak(tip, scene::highlight(level), colour);
            }
            painter.rect_filled(fill, 0.0, colour);
        }
    }
}

pub fn timecode(seconds: f64, fps: u32) -> String {
    let frames = (seconds * f64::from(fps)).round().max(0.) as u64;
    let sec = frames / u64::from(fps);
    format!(
        "{:02}:{:02}:{:02}.{:02}",
        sec / 3600,
        sec / 60 % 60,
        sec % 60,
        frames % u64::from(fps)
    )
}

#[cfg(test)]
mod lyric_tests {
    use super::*;
    use crate::lyrics::LyricsDocument;
    #[test]
    fn artwork_without_lyrics_uses_one_display_and_no_highlight_headroom() {
        use crate::lyrics::TrackArtwork;
        let stage = Stage {
            assets: Some(Arc::new(Assets {
                title: "Night window".into(),
                artist: "Demo".into(),
                art: Some(Arc::new(TrackArtwork {
                    size: [1, 1],
                    rgba: vec![255; 4],
                })),
                ..Default::default()
            })),
            camera: Camera::default().with_angles(0., 12.),
            ..Default::default()
        };
        let frame = Picture::default();
        let rect = area(0., 0., 1920., 1080.);
        for mode in [
            Mode::Subtitles,
            Mode::Screen,
            Mode::Wall,
            Mode::Page,
            Mode::Off,
        ] {
            let config = Config {
                hdr: true,
                cover_badge: true,
                meters: false,
                lyrics: Style {
                    mode,
                    wall_cover: true,
                    screen_cover: true,
                    hide_objects: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            let picture = Composition {
                settings: &config,
                stage: &stage,
                frame: &frame,
                timeline: Timeline {
                    start: 6 * 48_000,
                    end: 16 * 48_000,
                    rate: 48_000,
                    fps: config.fps,
                },
                index: u64::from(config.fps),
            };
            let (_, board, layer, _) = picture.layers(rect);
            let layer = layer.unwrap();
            assert!(layer.rows.is_empty() && layer.video_card.is_none());
            assert_eq!(layer.cover.is_some(), mode != Mode::Off);
            assert_eq!(layer.badge.is_some(), mode == Mode::Off);
            assert_eq!(board.is_some(), config.lyrics.embedded());
            if mode != Mode::Off {
                assert!((crate::export::monitor::preview_peak(&config, &stage) - 1.).abs() < 0.001);
            }
        }
    }

    #[test]
    fn clipped_source_clock_and_settled_layout_are_independent_of_camera_and_fps() {
        let stage = Stage {
            assets: Some(Arc::new(Assets {
                lyrics: LyricsDocument::parse(b"[00:00]old\n[00:07]new\n[00:11]next"),
                ..Default::default()
            })),
            ..Default::default()
        };
        let raw = Picture::default();
        for fps in [30, 60, 120] {
            let t = Timeline {
                start: 7 * 44100,
                end: 11 * 44100,
                rate: 44100,
                fps,
            };
            for mode in [
                Mode::Subtitles,
                Mode::Screen,
                Mode::Wall,
                Mode::Page,
                Mode::Off,
            ] {
                let mut cfg = Config::default();
                cfg.lyrics.mode = mode;
                let picture = Composition {
                    stage: &stage,
                    settings: &cfg,
                    frame: &raw,
                    timeline: t,
                    index: u64::from(fps / 2),
                };
                let rect = area(0., 0., 1080., 1920.);
                let output = picture.stage_rect(rect);
                let (_, board, layer, _) = picture.layers(output);
                if mode == Mode::Off {
                    assert!(layer.is_none());
                    continue;
                }
                let layer = layer.unwrap();
                assert_eq!(layer.ms, 7500);
                assert_eq!(layer.style.mode, mode);
                assert!(
                    layer
                        .rows
                        .iter()
                        .any(|r| r.active && r.text(&layer) == "new")
                );
                assert_eq!(board.is_some(), mode.physical());
                assert_eq!(rect == output, mode == Mode::Page);
            }
        }
    }

    #[test]
    #[cfg(feature = "master-export")]
    fn a_project_clip_keeps_the_outgoing_comment_and_its_fade() {
        let program = crate::export::project::tests::demo_program(serde_json::json!([
            {"at":"00:00","scene":{"lyrics":"page","cover":"off"}}
        ]));
        let stage = Stage {
            program: Some(Arc::new(program)),
            assets: Some(Arc::new(Assets {
                lyrics: LyricsDocument::parse(b"[00:00]old\n[00:07]new\n[00:11]next"),
                ..Default::default()
            })),
            ..Default::default()
        };
        let settings = Config::default();
        let frame = Picture::default();
        let lit = |start, index| {
            let picture = Composition {
                settings: &settings,
                stage: &stage,
                frame: &frame,
                timeline: Timeline {
                    start,
                    end: 12 * 48_000,
                    rate: 48_000,
                    fps: 60,
                },
                index,
            };
            let (_, _, layer, _) = picture.layers(area(0., 0., 1920., 1080.));
            layer
                .unwrap()
                .rows
                .iter()
                .find(|r| r.index == 0)
                .unwrap()
                .lit
        };
        for frame in 0..27 {
            let whole = lit(0, 7 * 60 + frame);
            assert!(whole > 0.);
            assert_eq!(whole.to_bits(), lit(7 * 48_000, frame).to_bits());
        }
    }

    #[test]
    #[cfg(feature = "master-export")]
    fn dual_screen_lyrics_and_bottom_subtitles_share_scene_viewport() {
        let program = crate::export::project::tests::demo_dual_program(serde_json::json!([
            {"at":"00:00","scene":{"lyrics":"screen","subtitles":true,"cover":"off"}},
            {"at":"00:02","scene":{"lyrics":"page","duration":0}}
        ]));
        let stage = Stage {
            program: Some(Arc::new(program)),
            assets: Some(Arc::new(Assets {
                lyrics: LyricsDocument::parse(b"[00:00]Song lyric"),
                ..Default::default()
            })),
            subtitles: Some(Arc::new(Assets {
                lyrics: LyricsDocument::parse(b"[00:00]Commentary line"),
                ..Default::default()
            })),
            ..Default::default()
        };
        let settings = Config::default();
        let frame = Picture::default();
        let at = |index| {
            let picture = Composition {
                settings: &settings,
                stage: &stage,
                frame: &frame,
                timeline: Timeline {
                    start: 0,
                    end: 4 * 48_000,
                    rate: 48_000,
                    fps: 60,
                },
                index,
            };
            picture.layers(area(0., 0., 1920., 1080.))
        };
        let (_, board, screen, subs) = at(30);
        let screen = screen.unwrap();
        let subs = subs.unwrap();
        assert!(board.is_some());
        assert_eq!(screen.style.mode, Mode::Screen);
        assert_eq!(subs.style.mode, Mode::Subtitles);
        assert!(subs.scene_uv.max.y < 1.);
        assert!((screen.scene_uv.max.y - subs.scene_uv.max.y).abs() < 1e-6);
        assert!(screen.rows.iter().any(|r| r.text(&screen) == "Song lyric"));
        assert!(subs.rows.iter().any(|r| r.text(&subs) == "Commentary line"));
        // Entering full-page mode yields the bottom subtitle card automatically.
        let (_, _, page, page_subs) = at(150);
        assert!(page.unwrap().pose.page >= 1.);
        assert!(page_subs.is_none());
    }

    #[test]
    fn a_clip_does_not_open_on_the_highlight_of_the_line_before_it() {
        let stage = Stage {
            assets: Some(Arc::new(Assets {
                lyrics: LyricsDocument::parse(b"[00:00]old\n[00:00]alt\n[00:07]new\n[00:11]next"),
                ..Default::default()
            })),
            ..Default::default()
        };
        let raw = Picture::default();
        for (rate, mode) in [44_100, 48_000]
            .into_iter()
            .flat_map(|rate| [Mode::Wall, Mode::Page].map(|mode| (rate, mode)))
        {
            let mut settings = Config::default();
            settings.lyrics.mode = mode;
            settings.lyrics.translation = crate::lyrics::Translation::Current;
            let cue = 7 * u64::from(rate);
            let old = |start, index| {
                let t = Timeline {
                    start,
                    end: 11 * u64::from(rate),
                    rate,
                    fps: 120,
                };
                let picture = Composition {
                    stage: &stage,
                    settings: &settings,
                    frame: &raw,
                    timeline: t,
                    index,
                };
                let (_, _, layer, _) = picture.layers(area(0., 0., 1920., 1080.));
                let layer = layer.unwrap();
                let mut rows = layer.rows.iter().filter(|r| r.index == 0);
                let lit = rows.next().unwrap().lit;
                (layer.since, lit, rows.any(|r| r.translated))
            };
            for frame in 0..54 {
                let (since, lit, sub) = old(cue, frame);
                assert!(since == 7000 && lit <= 0. && !sub, "{mode:?} {frame}");
                assert!(old(cue - u64::from(rate), frame + 120).1 > 0.);
                // At 44.1 kHz and 120 fps each frame spans 367.5 samples.
                // Even two samples of the previous line count on every frame.
                let (since, lit, sub) = old(cue - 2, frame);
                assert!(since == 6999 && lit > 0., "{mode:?} {frame}");
                assert_eq!(sub, frame <= 48, "{mode:?} {frame}");
            }
        }
    }
}

#[cfg(test)]
mod listener_tests {
    use super::*;
    use crate::export::config::Motion;
    use crate::scene_view::{ObjectView, SceneViewMirror};
    use crate::scene3d::camera::Preset;

    fn inside() -> Camera {
        let mut camera = Camera::default();
        camera.apply_preset(Preset::Listener, 1.);
        camera.advance(9.);
        camera
    }

    /// Two objects ahead: one that belongs to the room, one to the head.
    fn frame() -> Picture {
        let mirror = SceneViewMirror::new();
        let key = crate::decoder::PlaybackKey::new(1, 1);
        let ahead = ObjectView {
            active: true,
            gain: 1.,
            position: [0., 0., -0.9],
            ..Default::default()
        };
        mirror.write(
            key,
            [
                ObjectView {
                    element_id: 1,
                    ..ahead
                },
                ObjectView {
                    element_id: 2,
                    tracking: crate::decoder::ContentHeadTracking::HeadRelative,
                    ..ahead
                },
            ],
            0,
            48_000,
        );
        Picture {
            scene: mirror.read(key).unwrap(),
            ..Default::default()
        }
    }

    fn picture<'a>(settings: &'a Config, stage: &'a Stage, frame: &'a Picture) -> Composition<'a> {
        Composition {
            settings,
            stage,
            frame,
            timeline: Timeline {
                start: 0,
                end: 10 * 48_000,
                rate: 48_000,
                fps: settings.fps,
            },
            index: 0,
        }
    }

    #[test]
    fn master_overlays_and_mesh_include_the_same_last_group_and_skip_silent_beds() {
        let mirror = SceneViewMirror::new();
        let key = crate::decoder::PlaybackKey::new(1, 1);
        mirror.write(
            key,
            [ObjectView {
                element_id: 44,
                active: true,
                gain: 1.,
                position: [0., 0., -0.9],
                tracking: crate::decoder::ContentHeadTracking::HeadRelative,
                ..Default::default()
            }],
            0,
            48_000,
        );
        let mut data = frame();
        data.additional.push((
            mirror.read(key).unwrap(),
            crate::app::ObjectMeters::default(),
        ));
        let stage = Stage {
            camera: inside().with_angles(90., 0.),
            master: Some(MasterView {
                compact_palette: Some([(2, Color32::WHITE), (44, Color32::WHITE)].into()),
            }),
            ..Default::default()
        };
        let settings = Config {
            motion: Motion::Static,
            ..Default::default()
        };
        let view = picture(&settings, &stage, &data);
        let first = view.scene(false);
        let extra = view.additional(false);
        for annotations in [false, true] {
            let objects = view.objects(&first, &extra, annotations);
            assert_eq!(objects.len(), 2);
            assert_eq!(objects[0].display_number, 2);
            assert_eq!(objects[1].display_number, 44);
            assert!((objects[1].position[0] + 0.9).abs() < 1e-5);
        }
    }

    #[test]
    fn what_is_locked_to_the_head_turns_with_the_listeners_view_only() {
        let settings = Config {
            motion: Motion::Static,
            ..Default::default()
        };
        let frame = frame();
        let place = |stage: &Stage, slot| {
            let picture = picture(&settings, stage, &frame);
            let scene = picture.scene(false);
            picture.object(&scene, picture.levels(), slot).position
        };
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        let looking_left = Stage {
            camera: inside().with_angles(90., 0.),
            ..Default::default()
        };
        assert!(near(place(&looking_left, 0), [0., 0., -0.9]));
        assert!(near(place(&looking_left, 1), [-0.9, 0., 0.]));
        // Virtual speakers in the room play it from where it is.
        let manifest = crate::room_package::BUILTIN_MANIFEST;
        let room = crate::room_package::RoomGeometry::parse(manifest).unwrap();
        for (view, turned) in [
            (RoomView::new(&room, None), true),
            (RoomView::new(&room, None).played_by_speakers(), false),
        ] {
            let on_speakers = Stage {
                room: Some(view),
                ..looking_left.clone()
            };
            let expected = if turned {
                [-0.9, 0., 0.]
            } else {
                [0., 0., -0.9]
            };
            assert!(near(place(&on_speakers, 1), expected));
        }
        // An orbit round the scene moves nobody's head.
        let outside = Stage {
            camera: Camera::default().with_angles(90., 0.),
            ..Default::default()
        };
        for slot in 0..2 {
            assert_eq!(
                place(&outside, slot).map(f32::to_bits),
                [0., 0., -0.9_f32].map(f32::to_bits)
            );
        }
    }

    /// A picture that looks down shows the listener their own body, as the
    /// stage does, and a large room does not cut into it.
    #[test]
    fn looking_down_shows_the_listeners_own_body_in_the_picture_as_well() {
        use crate::scene3d::{figure::BODY_PART_COUNT, params};

        let settings = Config {
            motion: Motion::Static,
            ..Default::default()
        };
        let frame = Picture::default();
        let looking = |pitch, room| {
            let mut camera = inside();
            camera.look([0., pitch, 0.]);
            Stage {
                camera,
                room,
                ..Default::default()
            }
        };
        let portrait = area(0., 0., 1080., 1920.);
        for rect in [portrait, area(0., 0., 1920., 1080.)] {
            for pitch in [0., -65.] {
                let stage = looking(pitch, None);
                let mut mesh = MeshBuilder::default();
                let picture = picture(&settings, &stage, &frame);
                picture.geometry(rect, &mut mesh);
                let viewport = picture.stage_rect(rect);
                let (camera, ..) = picture.layers(viewport);
                let visible = mesh.solid.iter().any(|v| {
                    camera.faces(v.position, viewport.aspect_ratio())
                        && viewport.contains(camera.project(v.position, viewport))
                });
                assert_eq!(visible, pitch < 0., "{viewport:?}, pitch {pitch}");
                assert_eq!(
                    mesh.solid.len(),
                    if visible { BODY_PART_COUNT * 36 } else { 0 }
                );
            }
        }

        let manifest = crate::room_package::BUILTIN_MANIFEST;
        let mut room = crate::room_package::RoomGeometry::parse(manifest).unwrap();
        room.dimensions = [50., 40., 12.];
        room.listener = [25., 20., 1.2];
        let stage = looking(-60., Some(RoomView::new(&room, None)));
        let picture = picture(&settings, &stage, &frame);
        let rect = picture.stage_rect(portrait);
        let (camera, ..) = picture.layers(rect);
        let near = camera.eye(rect.aspect_ratio()).unwrap().near;
        assert!(near < params::LISTENER_NEAR / 2., "{near}");
    }

    #[test]
    fn the_plan_belongs_to_the_listeners_view_and_can_be_left_out() {
        let frame = frame();
        let rect = area(0., 0., 1920., 1080.);
        let marks = |camera, plan| {
            let settings = Config {
                motion: Motion::Static,
                meters: false,
                hud: false,
                plan,
                ..Default::default()
            };
            let stage = Stage {
                camera,
                ..Default::default()
            };
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let painter = Painter::new(ui.ctx().clone(), ui.layer_id(), rect);
                picture(&settings, &stage, &frame).overlay(&painter, rect, |_, _, _| {});
            });
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.fill == theme::INK))
                .count()
        };
        assert_eq!(marks(inside(), true), 1, "the listener in the plan");
        assert_eq!(marks(inside(), false), 0);
        assert_eq!(marks(Camera::default(), true), 0);
    }

    #[test]
    fn every_motion_turns_the_listener_with_their_view_and_nobody_outside_it() {
        for motion in [Motion::Static, Motion::Sway, Motion::Orbit, Motion::Pan] {
            let settings = Config {
                motion,
                ..Default::default()
            };
            let mut furthest = 0_f32;
            for step in 0..20_u8 {
                let at = |base| settings.camera(base, f64::from(step) / 2., 10.);
                let camera = at(inside());
                let [yaw, pitch, roll] = camera.listener_pose().unwrap();
                assert!((yaw - camera.azimuth_degrees()).abs() < 1e-4);
                assert!((pitch - camera.elevation_degrees()).abs() < 1e-4 && roll.abs() < 1e-6);
                furthest = furthest.max(yaw.abs());
                assert!(
                    at(Camera::default()).listener_pose().is_none(),
                    "{motion:?}"
                );
            }
            assert_eq!(furthest > 1., motion != Motion::Static, "{motion:?}");
        }
    }
}
