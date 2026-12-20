use std::sync::{Arc, OnceLock};

use eframe::egui::{self, IconData, Rect};

#[cfg(target_os = "macos")]
const PNG: &[u8] = include_bytes!("../assets/icons/app-macos.png");
#[cfg(not(target_os = "macos"))]
const PNG: &[u8] = include_bytes!("../assets/icons/app-windows.png");

/// Decode once: secondary viewport builders are recreated on every frame.
pub fn load() -> Arc<IconData> {
    static ICON: OnceLock<Arc<IconData>> = OnceLock::new();
    Arc::clone(ICON.get_or_init(|| {
        Arc::new(
            eframe::icon_data::from_png_bytes(PNG).expect("embedded app icon must be valid PNG"),
        )
    }))
}

// The 16 × 16 face from assets/icons/app-{macos,windows}.svg, dark to light.
// Each digit picks one opaque ceramic tone. The play mark has twice the resolution.
const TONES: [egui::Color32; 5] = [
    egui::Color32::from_rgb(194, 115, 56),
    egui::Color32::from_rgb(201, 122, 61),
    egui::Color32::from_rgb(206, 128, 66),
    egui::Color32::from_rgb(213, 138, 74),
    egui::Color32::from_rgb(220, 148, 83),
];
const FACE: [&[u8; 16]; 16] = [
    b"3222222221123111",
    b"3221232322122210",
    b"2233212132233234",
    b"1232211232321234",
    b"1112212222213210",
    b"1112122312223301",
    b"4322331121221233",
    b"3321321022221243",
    b"3344333443213312",
    b"3333333334223221",
    b"1212442221012221",
    b"2212333211112222",
    b"1211332221331133",
    b"3212233232111132",
    b"2233431122222321",
    b"3244330132222323",
];

/// Flat-coloured quads share exact edges, so antialiasing cannot open
/// seams between tiles when a cell covers a fractional number of pixels.
fn face(square: Rect) -> egui::Mesh {
    let unit = square.width() / 16.;
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices((16 * 16 + 4) * 4);
    mesh.reserve_triangles((16 * 16 + 4) * 2);
    for (y, row) in (0_u8..).zip(FACE) {
        for (x, digit) in (0_u8..).zip(row) {
            let origin = square.min + egui::vec2(f32::from(x), f32::from(y)) * unit;
            let tile = Rect::from_min_size(origin, egui::Vec2::splat(unit));
            mesh.add_colored_rect(tile, TONES[usize::from(*digit - b'0')]);
        }
    }

    // The SVG lights the top and left, and darkens the opposing edges.
    // All four bands are half a tile wide, composited in source order.
    let edge = unit / 2.;
    for (strip, tint) in [
        (
            square.with_max_y(square.top() + edge),
            egui::Color32::from_rgba_unmultiplied(237, 178, 118, 61),
        ),
        (
            square.with_max_x(square.left() + edge),
            egui::Color32::from_rgba_unmultiplied(237, 178, 118, 36),
        ),
        (
            square.with_min_y(square.bottom() - edge),
            egui::Color32::from_rgba_unmultiplied(130, 73, 35, 46),
        ),
        (
            square.with_min_x(square.right() - edge),
            egui::Color32::from_rgba_unmultiplied(130, 73, 35, 28),
        ),
    ] {
        mesh.add_colored_rect(strip, tint);
    }
    mesh
}

/// Paint the same square mark on the rail and the About page.
pub fn paint(painter: &egui::Painter, center: egui::Pos2, side: f32) {
    let square = Rect::from_center_size(center, egui::Vec2::splat(side));
    if !painter.is_visible() || !painter.clip_rect().intersects(square) {
        return;
    }
    painter.add(egui::Shape::mesh(face(square)));
    let p = |x: f32, y: f32| center + egui::vec2(x, y) * (side / 16.);
    // The player's stepped play mark uses a 32-unit grid. Each
    // half-point step is a whole pixel at 2x. Overlap the bars to
    // keep their shared left edge solid at fractional scales.
    for (right, half_height) in [
        (4., 0.5),
        (3.5, 1.),
        (2.5, 1.5),
        (1.5, 2.),
        (0.5, 2.5),
        (-0.5, 3.),
        (-1., 3.5),
        (-2., 4.),
    ] {
        painter.rect_filled(
            Rect::from_min_max(p(-2.5, -half_height), p(right, half_height)),
            0.,
            crate::theme::BACKGROUND,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn face_matches_both_icon_sources_tile_for_tile() {
        let mesh = face(Rect::from_min_size(
            egui::pos2(28., 24.),
            egui::Vec2::splat(456.),
        ));
        for svg in [
            include_str!("../assets/icons/app-macos.svg"),
            include_str!("../assets/icons/app-windows.svg"),
        ] {
            // Only the opaque 16 × 16 grid. Corners and drop shadows belong
            // to the platform icon, not to the in-app mark.
            let mut tiles = svg
                .lines()
                .filter(|line| line.contains(r#"width="28.5" height="28.5""#));
            for quad in mesh.vertices[..256 * 4].as_chunks::<4>().0 {
                let [r, g, b, a] = quad[0].color.to_array();
                assert_eq!(a, 255);
                let origin = quad[0].pos;
                let expected = format!(
                    r##"<rect x="{}" y="{}" width="28.5" height="28.5" fill="#{r:02X}{g:02X}{b:02X}" />"##,
                    origin.x, origin.y
                );
                assert_eq!(tiles.next().unwrap().trim(), expected);
            }
            assert!(tiles.next().is_none());
        }
    }

    #[test]
    fn mark_scales_with_its_square() {
        let ctx = egui::Context::default();
        for side in [16., 56.] {
            let center = egui::pos2(100., 100.);
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint(ui.painter(), center, side);
            });
            frame.textures_delta.clear();
            let mut symbol = Rect::NOTHING;
            let mut found = false;
            for item in &frame.shapes {
                match &item.shape {
                    egui::Shape::Mesh(mesh) => {
                        assert_eq!(
                            mesh.calc_bounds(),
                            Rect::from_center_size(center, egui::Vec2::splat(side))
                        );
                        let (tiles, rest) = mesh.vertices.as_chunks::<4>();
                        assert!(rest.is_empty());
                        assert_eq!(tiles.len(), 260);
                        for quad in &tiles[..256] {
                            assert_eq!(quad[3].pos - quad[0].pos, egui::Vec2::splat(side / 16.));
                            assert!(quad.iter().all(|v| v.color == quad[0].color));
                        }
                        assert_eq!(
                            tiles[256..]
                                .iter()
                                .map(|q| q[0].color.a())
                                .collect::<Vec<_>>(),
                            [61, 36, 46, 28]
                        );
                        found = true;
                    }
                    egui::Shape::Rect(r) if r.fill == crate::theme::BACKGROUND => {
                        symbol = symbol.union(r.rect);
                    }
                    _ => {}
                }
            }
            assert!(found);
            assert_eq!(symbol.size(), egui::vec2(6.5, 8.) * (side / 16.));
        }
    }
}
