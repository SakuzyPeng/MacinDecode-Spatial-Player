//! Shared screen-space drawing for the player and its offline compositor.
use super::{
    MeterReadout, decibel_cells, fade, loudness_fraction, nameplate_anchor, object_display_number,
    plate_alpha, readout_decibels,
};
use crate::{
    lyrics::layout::ease,
    scene_view::{LFE_METER_SLOT, LfeView, ObjectView},
    scene3d, theme,
};
use eframe::egui::{self, Align2, Stroke};

/// The bank composed into an exported video; the window's is `app::STAGE_BANK_WIDTH`.
#[cfg_attr(
    not(video_export),
    allow(dead_code, reason = "only the exported video composes this bank")
)]
pub(crate) const BANK_WIDTH: f32 = 240.;
pub(crate) const ROW_HEIGHT: f32 = 18.;
#[cfg_attr(
    not(video_export),
    allow(
        dead_code,
        reason = "the exported video keeps an English legend; the window draws tr::bank_legend"
    )
)]
pub(crate) const LEGEND: &str = "tick = gain · line = peak · red = clip";

pub(crate) fn object_label(slot: usize, object: &ObjectView) -> String {
    object
        .channel_label
        .map_or_else(|| object_display_number(slot).to_string(), str::to_owned)
}

pub(crate) fn lfe_label(index: usize, source_name: Option<&str>, single_zero: bool) -> String {
    source_name.map_or_else(
        || {
            if single_zero {
                "0".into()
            } else {
                format!("L{}", index + 1)
            }
        },
        str::to_owned,
    )
}

pub(crate) fn bank_rows(
    objects: &[ObjectView],
    lfes: &[LfeView],
    lfe_names: [Option<&'static str>; 2],
) -> Vec<(usize, String, ObjectView)> {
    lfes.iter()
        .enumerate()
        .map(|(i, lfe)| {
            let name = lfe_names[i];
            (
                LFE_METER_SLOT + i,
                lfe_label(i, name, lfes.len() == 1),
                ObjectView {
                    element_id: lfe.element_id,
                    channel_label: name,
                    active: lfe.active,
                    gain: lfe.gain,
                    ..Default::default()
                },
            )
        })
        .chain(
            objects
                .iter()
                .enumerate()
                .map(|(slot, obj)| (slot, object_label(slot, obj), *obj)),
        )
        .collect()
}

pub(crate) fn widest_label<'a>(
    painter: &egui::Painter,
    font: &egui::FontId,
    labels: impl Iterator<Item = &'a str>,
) -> f32 {
    // The label font is monospace and decoder channel names are ASCII.
    labels.max_by_key(|s| s.len()).map_or(0., |s| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), theme::TEXT)
            .size()
            .x
            .ceil()
    })
}

pub(crate) struct MeterPainter {
    scale: f32,
    font: egui::FontId,
    cell: f32,
    readout_width: f32,
    label_width: f32,
}
impl MeterPainter {
    pub(crate) fn new(painter: &egui::Painter, scale: f32) -> Self {
        let font = egui::FontId::monospace(scene3d::params::NAMEPLATE_TEXT_POINTS * scale);
        let width = |s: String| {
            painter
                .layout_no_wrap(s, font.clone(), theme::TEXT)
                .rect
                .width()
        };
        Self {
            scale,
            cell: width("0".into()),
            label_width: 16. * scale,
            readout_width: width("0".repeat(scene3d::params::NAMEPLATE_CELLS)),
            font,
        }
    }
    pub(crate) fn for_bank(
        painter: &egui::Painter,
        scale: f32,
        rows: &[(usize, String, ObjectView)],
    ) -> Self {
        let mut style = Self::new(painter, scale);
        style.label_width = style.label_width.max(widest_label(
            painter,
            &style.font,
            rows.iter().map(|(_, label, _)| label.as_str()),
        ));
        style
    }

    // Reserve a cell for the sign, align decimal readings to the right,
    // and keep infinity beside its sign in both the bank and the nameplates.
    fn readout(
        &self,
        painter: &egui::Painter,
        left: egui::Pos2,
        decibels: Option<f32>,
        colour: egui::Color32,
    ) {
        let (sign, magnitude) = decibel_cells(decibels);
        painter.text(left, Align2::LEFT_CENTER, sign, self.font.clone(), colour);
        let (offset, align) = if decibels.is_some() {
            (self.readout_width, Align2::RIGHT_CENTER)
        } else {
            (self.cell, Align2::LEFT_CENTER)
        };
        painter.text(
            left + egui::vec2(offset, 0.),
            align,
            magnitude,
            self.font.clone(),
            colour,
        );
    }

    /// Return the part of the fill available for a tip highlight, excluding
    /// the red clip indicator even while it is held after a peak.
    pub(crate) fn row(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        label: &str,
        object: &ObjectView,
        (level, peak, clipped): (f32, f32, bool),
        readout: MeterReadout,
    ) -> egui::Rect {
        let silent = level == 0.0;
        let value_right = rect.right();
        let decibels = readout_decibels(level, readout);

        painter.text(
            egui::pos2(rect.left() + self.label_width, rect.center().y),
            Align2::RIGHT_CENTER,
            label,
            self.font.clone(),
            // An inactive element has metadata the renderer would not
            // spatialize; its level is still real, its identity is not.
            if object.active {
                theme::TEXT
            } else {
                theme::MUTED
            },
        );

        let track = egui::Rect::from_min_max(
            egui::pos2(
                rect.left() + self.label_width + 8.0 * self.scale,
                rect.top() + 3.0 * self.scale,
            ),
            egui::pos2(
                value_right - self.readout_width - 8.0 * self.scale,
                rect.bottom() - 3.0 * self.scale,
            ),
        );
        let fill = draw_meter_track(
            painter,
            track,
            level,
            object.gain,
            peak,
            clipped,
            self.scale,
        );

        let colour = if clipped {
            theme::WARNING
        } else if silent {
            theme::MUTED
        } else {
            theme::TEXT
        };
        self.readout(
            painter,
            egui::pos2(value_right - self.readout_width, rect.center().y),
            (!silent).then_some(decibels),
            colour,
        );
        fill
    }
}
/// One meter row's track: the level, the gain it was asked for, the peak
/// marker and a clip.
fn draw_meter_track(
    painter: &egui::Painter,
    track: egui::Rect,
    level: f32,
    gain: f32,
    peak: f32,
    clipped: bool,
    scale: f32,
) -> egui::Rect {
    /// The sliver of track at full scale that a clip lights up.
    const CLIP_SEGMENT: f32 = 3.0;

    // Square ends, like every mark in design A.
    painter.rect_filled(track, 0.0, theme::HOVER);
    let filled = track.width() * loudness_fraction(level);
    let mut fill = egui::Rect::from_min_size(track.min, egui::vec2(filled, track.height()));
    painter.rect_filled(fill, 0.0, theme::ACCENT);
    // Gain on the same scale as the level, which is the whole point of putting
    // them on one track: a fill far short of the tick is an object that was
    // positioned and gained and has nothing in its track.
    let gain_x = track.left() + track.width() * loudness_fraction(gain);
    painter.line_segment(
        [
            egui::pos2(gain_x, track.top()),
            egui::pos2(gain_x, track.bottom()),
        ],
        Stroke::new(scale, theme::MUTED),
    );
    if peak > 0.0 {
        let peak_x = track.left() + track.width() * loudness_fraction(peak);
        painter.line_segment(
            [
                egui::pos2(peak_x, track.top()),
                egui::pos2(peak_x, track.bottom()),
            ],
            Stroke::new(1.5 * scale, theme::INK),
        );
    }
    if clipped {
        // At the right end, because that is where full scale is.
        let left = track.right() - CLIP_SEGMENT * scale;
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(left, track.top()),
                egui::vec2(CLIP_SEGMENT * scale, track.height()),
            ),
            0.0,
            theme::WARNING,
        );
        fill.max.x = fill.right().min(left).max(fill.left());
    }
    fill
}

/// Nearer ahead of the eye than this, a plate would swing across the picture
/// with the least turn of the head.
const NAMEPLATE_NEAR: f32 = 0.12;

/// How much of a plate has to go so as not to cover what is read behind it:
/// all of it once half of it is over that area.
fn coverage(area: egui::Rect, plate: egui::Rect) -> f32 {
    let over = area.intersect(plate);
    if over.is_positive() {
        ease(2.0 * over.area() / plate.area())
    } else {
        0.0
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "optional protected area shares the scene projection"
)]
pub(crate) fn nameplates(
    painter: &egui::Painter,
    camera: &scene3d::camera::Camera,
    stage: egui::Rect,
    objects: &[scene3d::scene::SceneObject<'_>],
    room: Option<scene3d::switch::InRoom<'_>>,
    readout: MeterReadout,
    scale: f32,
    protected: Option<(egui::Rect, f32)>,
) {
    let style = MeterPainter::new(painter, scale);
    let pad = scene3d::params::NAMEPLATE_PAD_POINTS * scale;
    let strip = scene3d::params::NAMEPLATE_STRIP_POINTS * scale;
    let plate_width = style.readout_width + 2. * pad;
    let plate_height = style.font.size + strip + 6. * scale;
    // Farthest first, so a nearer plate lands on top of the one behind it.
    // Without a depth buffer this is the only ordering available, and it is
    // at least the ordering the objects themselves have.
    let direction = camera.direction();
    let eye = camera.eye(stage.aspect_ratio());
    let mut plates: Vec<_> = objects
        .iter()
        .filter(|object| object.active)
        .filter_map(|object| {
            let ([x, y, z], height) = nameplate_anchor(object, room, camera.entered())?;
            let depth = x * direction[0] + y * direction[1] + z * direction[2];
            let point = [x, y + height / 2.0 + scene3d::params::NAMEPLATE_OFFSET, z];
            // From among the objects each is at a distance of its own, and the
            // ones behind have no place in the picture to be named at.
            let (depth, clear) = match eye {
                Some(eye) if eye.depth(point) <= NAMEPLATE_NEAR => return None,
                Some(eye) => (-eye.away(point), 1.0 - eye.crowding([x, y, z])),
                None => (depth, 1.0),
            };
            Some((depth, point, object, clear))
        })
        .collect();
    plates.sort_by(|(left, ..), (right, ..)| left.total_cmp(right));

    let painter = painter.with_clip_rect(stage);
    for (_, point, object, clear) in plates {
        let anchor = camera.project(point, stage);
        let plate = egui::Rect::from_min_size(
            egui::pos2(anchor.x - plate_width / 2.0, anchor.y - plate_height),
            egui::vec2(plate_width, plate_height),
        );
        let covering = protected.map_or(0.0, |(area, amount)| amount * coverage(area, plate));
        // A plate that says nothing but -∞ forever is what crowds the
        // view, so it steps back as soon as it has nothing to report and,
        // once the fade has carried it all the way out, is not laid out at
        // all. The count above the stage is where that object is accounted
        // for from then on.
        let silent = object.loudness == 0.0;
        let alpha = plate_alpha(silent, object.presence) * clear * (1.0 - covering);
        if alpha <= 0.0 {
            continue;
        }
        painter.rect_filled(plate, (2.5 * scale).round(), fade(theme::INK, 0.70 * alpha));

        // The sign owns its own cell and the digits are right-aligned
        // against the last, so neither walks sideways as the level moves.
        // Infinity has no decimal point to align, so it sits next to the
        // sign instead — which is what keeps the sign itself still in every
        // state the readout has.
        let decibels = readout_decibels(object.loudness, readout);
        let baseline = plate.top() + (plate.height() - strip) / 2.0;
        let text_colour = if decibels > readout.offset_decibels() - 0.5 && !silent {
            fade(theme::WARNING, alpha)
        } else {
            fade(theme::BACKGROUND, alpha)
        };
        style.readout(
            &painter,
            egui::pos2(plate.left() + pad, baseline),
            (!silent).then_some(decibels),
            text_colour,
        );

        // The same value as a strip, which is what makes a row of plates
        // scannable without reading every digit.
        let filled = plate_width * loudness_fraction(object.loudness);
        let track = egui::Rect::from_min_size(
            egui::pos2(plate.left(), plate.bottom() - strip),
            egui::vec2(plate_width, strip),
        );
        painter.rect_filled(track, 0.0, fade(theme::INK, 0.35 * alpha));
        painter.rect_filled(
            egui::Rect::from_min_size(track.min, egui::vec2(filled, strip)),
            0.0,
            fade(theme::ACCENT, alpha),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d::{camera::Camera, scene::SceneObject};
    use egui::{Rect, pos2, vec2};

    #[test]
    fn a_plate_gives_way_to_what_is_read_behind_it_by_degrees() {
        let ctx = egui::Context::default();
        let object = SceneObject {
            active: true,
            gain: 1.,
            loudness: 0.5,
            presence: 1.,
            ..Default::default()
        };
        let stage = Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 600.));
        // The opacity and the area of the plate itself.
        let plate = |protected| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                nameplates(
                    ui.painter(),
                    &Camera::default(),
                    stage,
                    std::slice::from_ref(&object),
                    None,
                    MeterReadout::Fast,
                    1.,
                    protected,
                );
            });
            output.textures_delta.clear();
            output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) => Some((r.fill.a(), r.rect)),
                _ => None,
            })
        };
        let (whole, area) = plate(None).unwrap();
        let below = |depth: f32| {
            let top = area.bottom() - depth * area.height();
            Rect::from_min_max(pos2(0., top), stage.max)
        };
        let shown = |depth, amount| plate(Some((below(depth), amount))).map_or(0, |(a, _)| a);
        assert_eq!((shown(-0.1, 1.), shown(1., 0.)), (whole, whole));
        let partly = [0.1, 0.2, 0.3, 0.4].map(|depth| shown(depth, 1.));
        assert!(partly[0] < whole && partly[3] > 0 && partly.is_sorted_by(|a, b| a > b));
        assert_eq!((shown(0.5, 1.), shown(1., 1.)), (0, 0));
        // Over the line altogether it follows the rest, as its cube does.
        assert!(shown(1., 0.5).abs_diff(whole / 2) < 2);
    }
}
