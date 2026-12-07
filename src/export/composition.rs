#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "bounded meter counts and screen coordinates are drawn in egui points; timecode rounds to a display frame"
)]
use super::config::Config;
use crate::{
    app::MeterReadout,
    backend::offline::Picture,
    scene_view::LFE_METER_SLOT,
    scene3d::{
        camera::Camera,
        figure::Figure,
        gpu::SceneCallback,
        mesh::MeshBuilder,
        room::RoomView,
        scene::{self, SceneInput, SceneObject},
        skin::Skin,
        switch::InRoom,
    },
    theme,
};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Rect, pos2, vec2};
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct Stage {
    pub title: String,
    pub camera: Camera,
    pub figure: Figure,
    pub seated: bool,
    pub skin: Option<Arc<Skin>>,
    pub room: Option<RoomView>,
}
pub struct Composition<'a> {
    pub settings: &'a Config,
    pub stage: &'a Stage,
    pub frame: &'a Picture,
    pub seconds: f64,
    pub source_seconds: f64,
    pub duration: f64,
}
impl Composition<'_> {
    fn scale(rect: Rect) -> f32 {
        rect.width().min(rect.height()) / 540.0
    }
    pub fn stage_rect(&self, rect: Rect) -> Rect {
        let mut stage = rect;
        if self.settings.meters {
            if self.settings.right {
                stage.max.x -= 126.0 * Self::scale(rect);
            } else {
                stage.max.y -= 62.0 * Self::scale(rect);
            }
        }
        stage
    }
    fn camera(&self) -> Camera {
        self.settings
            .camera(self.stage.camera, self.seconds, self.duration)
    }
    fn room(&self) -> Option<InRoom<'_>> {
        self.stage
            .room
            .as_ref()
            .filter(|_| self.settings.room)
            .map(|view| InRoom {
                view,
                progress: 1.0,
            })
    }
    fn levels(&self) -> &[f32] {
        if self.settings.readout == MeterReadout::Momentary {
            &self.frame.momentary
        } else {
            &self.frame.fast
        }
    }
    fn object(&self, slot: usize) -> SceneObject<'_> {
        let f = &self.frame.scene;
        let o = &f.objects()[slot];
        SceneObject {
            display_number: slot as u64 + 1,
            element_id: o.element_id,
            position: o.position,
            active: o.active,
            gain: o.gain,
            loudness: self.levels()[slot],
            presence: 1.0,
            head_locked: o.tracking.head_locked(),
            screen_reference: o.screen_reference,
            trail: if self.settings.trails {
                f.trail(slot)
            } else {
                &[]
            },
            trail_jumps: f.trail_jumps(slot),
            trail_loudness: if self.settings.readout == MeterReadout::Momentary {
                f.trail_momentary(slot)
            } else {
                f.trail_loudness(slot)
            },
            lfe_slot: None,
        }
    }
    pub fn geometry(&self, rect: Rect, mesh: &mut MeshBuilder) -> SceneCallback {
        let stage = self.stage_rect(rect);
        let camera = self.camera();
        let objects = self
            .frame
            .scene
            .objects()
            .iter()
            .enumerate()
            .map(|(i, _)| self.object(i))
            .collect::<Vec<_>>();
        let lfes = self.frame.scene.lfes().count();
        scene::build(
            mesh,
            &camera,
            stage.height() / Self::scale(rect),
            SceneInput {
                objects: &objects,
                show_element_numbers: self.settings.labels,
                show_loudness: true,
                hide_floor_marks: !self.settings.trails,
                has_lfe: lfes > 0,
                lfe_count: lfes,
                figure: self.stage.figure,
                seating: f32::from(self.stage.seated),
                skin: self.stage.skin.as_deref(),
                room: self.room(),
            },
        );
        SceneCallback::new(mesh, camera.view_projection(stage.aspect_ratio()))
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
    pub fn overlay(&self, painter: &Painter, rect: Rect, peak: impl FnMut(Rect, f32)) {
        let scale = Self::scale(rect);
        let stage = self.stage_rect(rect);
        let stage_painter = painter.with_clip_rect(stage);
        let camera = self.camera();
        let mono = FontId::monospace(10.5 * scale);
        if self.settings.labels {
            for i in 0..self.frame.scene.objects().len() {
                let object = self.object(i);
                if !object.active {
                    continue;
                }
                let [x, y, z] = scene::object_position(&object, object.position, self.room());
                let pos = camera.project([x, y + 0.12, z], stage);
                let text = if self.settings.db {
                    format!(
                        "{}  {} {}",
                        i + 1,
                        self.db(object.loudness),
                        if self.settings.readout == MeterReadout::Momentary {
                            "LUFS-M"
                        } else {
                            "dBFS"
                        }
                    )
                } else {
                    (i + 1).to_string()
                };
                let galley = stage_painter.layout_no_wrap(text, mono.clone(), theme::INK);
                let label = Align2::CENTER_BOTTOM.anchor_size(pos, galley.size());
                stage_painter.rect_filled(label.expand(2.0 * scale), 0.0, theme::SURFACE);
                stage_painter.galley(label.min, galley, theme::INK);
            }
        }
        if self.settings.hud {
            stage_painter.text(
                stage.min + vec2(12., 10.) * scale,
                Align2::LEFT_TOP,
                &self.stage.title,
                FontId::proportional(15. * scale),
                theme::INK,
            );
            stage_painter.text(
                stage.right_top() + vec2(-12., 10.) * scale,
                Align2::RIGHT_TOP,
                timecode(self.source_seconds, self.settings.fps),
                mono.clone(),
                theme::TEXT,
            );
        }
        if self.settings.meters {
            self.draw_meters(painter, rect, scale, &mono, peak);
        }
    }
    fn draw_meters(
        &self,
        painter: &Painter,
        rect: Rect,
        scale: f32,
        mono: &FontId,
        mut peak: impl FnMut(Rect, f32),
    ) {
        let stage = self.stage_rect(rect);
        let slots = self
            .frame
            .scene
            .objects()
            .iter()
            .enumerate()
            .map(|(i, _)| (i, (i + 1).to_string()))
            .chain(
                self.frame
                    .scene
                    .lfes()
                    .enumerate()
                    .map(|(i, _)| (LFE_METER_SLOT + i, format!("L{}", i + 1))),
            )
            .collect::<Vec<_>>();
        let right = self.settings.right;
        let bank = Rect::from_min_max(
            if right {
                stage.right_top()
            } else {
                stage.left_bottom()
            },
            rect.max,
        );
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
        let unit = if right {
            bank.height() - 15. * scale
        } else {
            bank.width()
        } / slots.len().max(1) as f32;
        for (j, (slot, label)) in slots.into_iter().enumerate() {
            let at = bank.min
                + vec2(
                    if right { 0.0 } else { j as f32 * unit },
                    15. * scale + if right { j as f32 * unit } else { 0.0 },
                );
            let level = self.levels()[slot];
            let width = if right { bank.width() } else { unit } - 2. * scale;
            let height = if right {
                (unit * 0.22).min(4. * scale)
            } else {
                6. * scale
            };
            let track =
                Rect::from_min_size(at + vec2(0., 12. * scale), vec2(width.max(1.), height));
            painter.text(at, Align2::LEFT_TOP, label, mono.clone(), theme::INK);
            if width > 44. * scale {
                painter.text(
                    pos2(at.x + width, at.y),
                    Align2::RIGHT_TOP,
                    self.db(level),
                    mono.clone(),
                    theme::MUTED,
                );
            }
            painter.rect_filled(track, 0.0, theme::HOVER);
            let f = (1. + 20. * level.max(1e-6).log10() / 60.).clamp(0., 1.);
            let fill =
                Rect::from_min_size(track.min, egui::vec2(track.width() * f, track.height()));
            if fill.width() > 0. && level > 0. {
                let tip = Rect::from_min_max(
                    pos2((fill.right() - 2. * scale).max(fill.left()), fill.top()),
                    fill.max,
                );
                peak(tip, (level.sqrt() * 2.).min(1.));
            }
            painter.rect_filled(
                fill,
                0.0,
                if level >= 1. {
                    Color32::from_rgb(176, 72, 58)
                } else {
                    theme::ACCENT
                },
            );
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
