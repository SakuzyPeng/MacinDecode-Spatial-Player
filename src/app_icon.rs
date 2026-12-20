use std::sync::{Arc, OnceLock};

use eframe::egui::{self, IconData};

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

/// The rail and About share the square, shadow-free artwork on every platform.
pub fn artwork(ctx: &egui::Context) -> egui::TextureId {
    let key = egui::Id::new("player-icon-artwork");
    if let Some(texture) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return texture.id();
    }
    let texture = ctx.load_texture("player-icon", square_image(), egui::TextureOptions::NEAREST);
    let id = texture.id();
    ctx.data_mut(|d| d.insert_temp(key, texture));
    id
}

fn square_image() -> egui::ColorImage {
    // app-windows.svg places its 456×456 face at (28, 24) on a 512×512
    // canvas. The embedded PNG is rendered at half that resolution.
    let face = image::load_from_memory_with_format(
        include_bytes!("../assets/icons/app-windows.png"),
        image::ImageFormat::Png,
    )
    .expect("embedded square app icon must be valid PNG")
    .crop_imm(14, 12, 228, 228)
    .into_rgba8();
    egui::ColorImage::from_rgba_unmultiplied(
        [face.width() as usize, face.height() as usize],
        face.as_raw(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_artwork_fills_all_four_corners() {
        let image = square_image();
        let [w, h] = image.size;
        assert_eq!(w, h);
        let triangle = image[(w / 2, h / 2)];
        for corner in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            let pixel = image[corner];
            assert_eq!(pixel.a(), 255);
            assert!(pixel.r() > pixel.g() && pixel.g() > pixel.b());
            assert!(pixel.b() < triangle.b());
        }
    }
}
