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

/// Paint the same stepped mark on the rail and the About page.
pub fn paint(painter: &egui::Painter, center: egui::Pos2, side: f32, color: egui::Color32) {
    let p = |x: f32, y: f32| center + egui::vec2(x, y) * (side / 16.);
    painter.rect_filled(Rect::from_min_max(p(-8., -8.), p(8., 8.)), 0., color);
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
    fn mark_scales_with_its_square() {
        let ctx = egui::Context::default();
        for side in [16., 64.] {
            let center = egui::pos2(100., 100.);
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint(ui.painter(), center, side, crate::theme::ACCENT);
            });
            frame.textures_delta.clear();
            let shape = |c| {
                frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(r) if r.fill == c => Some(r.rect),
                        _ => None,
                    })
                    .reduce(Rect::union)
                    .unwrap()
            };
            assert_eq!(
                shape(crate::theme::ACCENT),
                Rect::from_center_size(center, egui::Vec2::splat(side))
            );
            assert_eq!(
                shape(crate::theme::BACKGROUND).height().to_bits(),
                (side / 2.).to_bits()
            );
        }
    }
}
