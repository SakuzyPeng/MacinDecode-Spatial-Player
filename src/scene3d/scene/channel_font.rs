//! Five columns by seven rows. Bit 4 is the leftmost lamp of each row.
use super::{LabelFace, add_face_digit, face_label_point};
use crate::scene3d::mesh::{MeshBuilder, Rgb, ViewContext, dot};

const PITCH: f32 = 1.0 / 7.0;
// Three five-column characters separated by two one-column gaps.
const PANEL_CELLS: u16 = 17;

// One glyph per line so its seven row masks can be read together.
#[rustfmt::skip]
const fn rows(letter: u8) -> [u8; 7] {
    match letter {
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'a' => [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
        b'b' => [0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b11110],
        b'c' => [0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10000, 0b01110],
        b'd' => [0b00001, 0b00001, 0b01101, 0b10011, 0b10001, 0b10001, 0b01111],
        b'e' => [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
        b'f' => [0b00110, 0b01000, 0b01000, 0b11110, 0b01000, 0b01000, 0b01000],
        b'g' => [0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b01110],
        b'h' => [0b10000, 0b10000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
        b'i' => [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'j' => [0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
        b'k' => [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
        b'l' => [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'm' => [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10101, 0b10001],
        b'n' => [0b00000, 0b00000, 0b10110, 0b11001, 0b10001, 0b10001, 0b10001],
        b'o' => [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
        b'p' => [0b00000, 0b00000, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000],
        b'q' => [0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001],
        b'r' => [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
        b's' => [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
        b't' => [0b01000, 0b01000, 0b11110, 0b01000, 0b01000, 0b01001, 0b00110],
        b'u' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101],
        b'v' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'w' => [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
        b'x' => [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
        b'y' => [0b00000, 0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
        b'z' => [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
        b'-' => [0b00000, 0b00000, 0b00000, 0b01110, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

/// Keep the centre lamp on the face centre, including on rectangular cabinets.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive dimensions of a cube or LFE cabinet in lamp cells"
)]
fn grid_extent(length: f32, step: f32) -> u16 {
    let whole_cells = ((length / step + 0.001) as u16).max(PANEL_CELLS);
    (whole_cells - 1) | 1
}

pub(super) fn draw(
    mesh: &mut MeshBuilder,
    text: &[u8],
    centre: [f32; 3],
    mut face: LabelFace,
    [width, height]: [f32; 2],
    (surface, ink): (Rgb, Rgb),
    view: &ViewContext,
) {
    let width = width * crate::scene3d::params::CHANNEL_LABEL_FACE_FILL;
    let height = height * crate::scene3d::params::CHANNEL_LABEL_FACE_FILL;
    let base_pitch = width.min(height) / f32::from(PANEL_CELLS);
    let max_lines = usize::from((grid_extent(height, base_pitch) + 1) / 8);
    // A cube holds three characters per line, two lines high. Only an
    // unfamiliar label exceeding the entire field could require a finer pitch.
    let min_columns =
        u16::try_from(text.len().div_ceil(max_lines) * 6 - 1).expect("bounded channel name");
    let step = base_pitch.min(width / f32::from(min_columns));
    let cols = grid_extent(width, step);
    let rows_available = grid_extent(height, step);
    let line_count = text.len().div_ceil(usize::from((cols + 1) / 6));
    let chars_per_line = text.len().div_ceil(line_count);
    let text_rows = u16::try_from(line_count * 8 - 1).expect("bounded channel name");
    let top = (rows_available - text_rows) / 2;
    face.scale = step / PITCH;

    let middle = face_label_point(centre, face, [0.0; 2]);
    let projected = step * dot(face.normal, view.toward_eye(middle)).abs()
        / view.units_per_point_at(middle).max(f32::EPSILON);
    let detail = ((projected - 1.0) / 2.0).clamp(0.0, 1.0);
    let half = PITCH * (0.48 - 0.08 * detail);
    let unlit = surface.lerp(ink, 0.07 * detail);
    for row in 0..rows_available {
        let text_row = row.checked_sub(top).filter(|r| *r < text_rows && r % 8 < 7);
        if text_row.is_none() && detail == 0.0 {
            continue;
        }
        let line = text_row.map_or(&[][..], |r| {
            let start = usize::from(r / 8) * chars_per_line;
            &text[start..text.len().min(start + chars_per_line)]
        });
        let line_width =
            u16::try_from((line.len() * 6).saturating_sub(1)).expect("bounded channel name");
        let left = (cols - line_width) / 2;
        let y = (f32::from(rows_available / 2) - f32::from(row)) * PITCH;
        let columns = if detail == 0.0 {
            left..left + line_width
        } else {
            0..cols
        };
        for col in columns {
            let cell = col
                .checked_sub(left)
                .filter(|c| *c < line_width && c % 6 < 5);
            let x = (f32::from(col) - f32::from(cols / 2)) * PITCH;
            let lit = if let (Some(r), Some(c)) = (text_row, cell) {
                let glyph = line[usize::from(c / 6)];
                if glyph.is_ascii_digit() {
                    if r % 8 == 3 && c % 6 == 2 {
                        add_face_digit(mesh, glyph, centre, face, [x, y], ink, view);
                    }
                    continue;
                }
                rows(glyph)[usize::from(r % 8)] & (0b10000 >> (c % 6)) != 0
            } else {
                false
            };
            if !lit && detail == 0.0 {
                continue;
            }
            let corners = [
                [x - half, y - half],
                [x + half, y - half],
                [x + half, y + half],
                [x - half, y + half],
            ]
            .map(|point| face_label_point(centre, face, point));
            mesh.add_face_mark(corners, if lit { ink } else { unlit }, view);
        }
    }
}
