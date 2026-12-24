//! A cover mounted like a print: set into a window cut out of a sheet of
//! board, with a fine line around the cut (`docs/LIBRARY_PLAN.md`, "视觉规则").
//! The displays in the scene cut the same window into their own surface
//! (`lyrics::paint`).
use super::{egui, lyric_ui::corners, theme};
use egui::emath::GuiRounding as _;
use egui::{Color32, ColorImage, Mesh, Painter, Rect, Stroke, StrokeKind, Vec2, epaint::RectShape};

/// From the picture to the outer edge of the cut.
const CUT: f32 = 3.;
/// From the picture to the outer edge of the line around it.
const LINE: f32 = 8.;
/// The edge of the paper's tile, in physical pixels.
const TILE: usize = 256;

/// The sheet of board. Its paper is made once, the first time it is drawn.
#[derive(Default)]
pub(super) struct Board {
    paper: Option<egui::TextureHandle>,
}

impl Board {
    pub(super) fn paint(&mut self, painter: &Painter, sheet: Rect) {
        let paper = self.paper.get_or_insert_with(|| {
            let options = egui::TextureOptions {
                wrap_mode: egui::TextureWrapMode::Repeat,
                ..egui::TextureOptions::NEAREST
            };
            painter.ctx().load_texture("mount-board", paper(), options)
        });
        // One texel to a pixel, so the fibres stay as fine as the display.
        #[allow(clippy::cast_precision_loss, reason = "a small constant")]
        let tiles = painter.pixels_per_point() / TILE as f32;
        let uv = Rect::from_min_size(egui::Pos2::ZERO, sheet.size() * tiles);
        painter.add(RectShape::filled(sheet, 0., Color32::WHITE).with_texture(paper.id(), uv));
    }
}

/// Fibres along both axes around the board's colour. The tile repeats without
/// a seam, and averages to the flat colour.
fn paper() -> ColorImage {
    /// Texels a fibre is smeared over.
    const LENGTH: usize = 9;
    let noise = |x: usize, y: usize, axis: u32| {
        #[allow(clippy::cast_possible_truncation, reason = "a texel within the tile")]
        let [x, y] = [x % TILE, y % TILE].map(|v| v as u32);
        let mut h = x.wrapping_mul(374_761_393)
            ^ y.wrapping_mul(668_265_263)
            ^ axis.wrapping_mul(2_246_822_519);
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        f32::from(((h ^ (h >> 16)) & 0xff) as u8) / 255. - 0.5
    };
    let pixels = (0..TILE * TILE)
        .map(|i| {
            let (x, y) = (i % TILE, i / TILE);
            let fibre: f32 = (0..LENGTH)
                .map(|d| noise(x + d, y, 1) + noise(x, y + d, 2))
                .sum();
            // Shade shows on a light sheet, a brighter fibre hardly does.
            let level = 1.8 + fibre * if fibre < 0. { 4.4 } else { 0.65 };
            let [red, green, blue, _] = theme::BOARD.to_array().map(|c| {
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "clamped to a byte"
                )]
                let c = (f32::from(c) + level).round().clamp(0., 255.) as u8;
                c
            });
            Color32::from_rgb(red, green, blue)
        })
        .collect();
    ColorImage::new([TILE; 2], pixels)
}

/// The picture at its own ratio, as large as `area` allows, on whole pixels.
pub(super) fn fit(picture: Vec2, area: Rect, scale: f32) -> Rect {
    let size = picture * (area.width() / picture.x).min(area.height() / picture.y);
    // A very thin panorama can round to zero pixels on the short axis.
    Rect::from_center_size(area.center(), size.max(Vec2::splat(1. / scale))).round_to_pixels(scale)
}

/// What surrounds the picture: the cut, a strip of plain paper and the line.
pub(super) fn window(painter: &Painter, picture: Rect) {
    let whole = |v: f32| v.round_to_pixels(painter.pixels_per_point());
    painter.rect(
        picture.expand(whole(LINE)),
        0.,
        theme::PANEL,
        Stroke::new(1., theme::MUTED),
        StrokeKind::Inside,
    );
    painter.add(cut(picture, whole(CUT)));
}

/// The four faces of the cut, meeting in mitred corners.
fn cut(picture: Rect, width: f32) -> Mesh {
    let [outer, inner] = [picture.expand(width), picture].map(corners);
    let mut mesh = Mesh::default();
    for ((i, first), tone) in (0..4).zip((0..).step_by(4)).zip(theme::BOARD_CUT) {
        let next = (i + 1) % 4;
        for corner in [outer[i], outer[next], inner[next], inner[i]] {
            mesh.colored_vertex(corner, tone);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_paper_keeps_the_boards_colour_and_repeats_without_a_seam() {
        let tile = paper();
        let level = |x: usize, y: usize, channel: usize| {
            f32::from(tile.pixels[y % TILE * TILE + x % TILE].to_array()[channel])
        };
        let texels = || (0..TILE).flat_map(|y| (0..TILE).map(move |x| (x, y)));
        #[allow(clippy::cast_precision_loss, reason = "a small constant")]
        let mean = |values: f32, lines: usize| values / (lines * TILE) as f32;
        for (channel, board) in theme::BOARD.to_array()[..3].iter().enumerate() {
            let board = f32::from(*board);
            let sum = texels().map(|(x, y)| level(x, y, channel) - board).sum();
            assert!(mean(sum, TILE).abs() < 0.75, "{}", mean(sum, TILE));
            // Fibres, not stains: visible, and nowhere near the ink.
            let furthest = texels()
                .map(|(x, y)| (level(x, y, channel) - board).abs())
                .fold(0., f32::max);
            assert!((8. ..36.).contains(&furthest), "{furthest}");
        }
        // The step over either edge is no larger than the steps inside.
        for across in [true, false] {
            let step = |a: usize, b: usize| {
                let (a, b) = if across {
                    (level(a, b, 0), level(a + 1, b, 0))
                } else {
                    (level(b, a, 0), level(b, a + 1, 0))
                };
                (a - b).abs()
            };
            let inside = texels().map(|(a, b)| step(a, b)).sum();
            let edge = (0..TILE).map(|b| step(TILE - 1, b)).sum();
            assert!(mean(edge, 1) < mean(inside, TILE) * 1.4);
        }
    }

    #[test]
    fn the_picture_keeps_its_ratio_and_lands_on_whole_pixels() {
        let area = Rect::from_min_max(pos2(16., 73.), pos2(313., 401.));
        for (w, h) in [(1000., 1000.), (470., 769.), (1300., 910.), (3000., 40.)] {
            for scale in [1., 1.25, 1.5, 2.] {
                let r = fit(vec2(w, h), area, scale);
                assert!(area.expand(0.51 / scale).contains_rect(r), "{r:?}");
                assert!((r.center() - area.center()).length() <= 0.75 / scale);
                assert!((r.width() - r.height() * w / h).abs() * scale <= 1.01 * (1. + w / h));
                for edge in [r.left(), r.top(), r.right(), r.bottom()] {
                    assert!((edge * scale - (edge * scale).round()).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn the_four_faces_of_the_cut_meet_around_the_picture() {
        let picture = Rect::from_min_max(pos2(40., 50.), pos2(140., 210.));
        let mesh = cut(picture, CUT);
        let area = |points: [egui::Pos2; 3]| {
            let [a, b, c] = points;
            ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.
        };
        let covered: f32 = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| area(t.map(|i| mesh.vertices[i as usize].pos)))
            .sum();
        assert!((covered - picture.expand(CUT).area() + picture.area()).abs() < 0.01);
        // Light comes from above: the upper face lies in shade, the lower one
        // is the brightest.
        let tone = |i: usize| theme::BOARD_CUT[i].intensity();
        assert!(tone(0) < tone(3) && tone(3) < tone(1) && tone(1) < tone(2));
        assert_eq!(mesh.vertices[0].color, theme::BOARD_CUT[0]);
        assert!(mesh.vertices[..4].iter().all(|v| v.pos.y <= picture.top()));
    }
}
