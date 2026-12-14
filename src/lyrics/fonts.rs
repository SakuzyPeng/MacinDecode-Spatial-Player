//! A separate glyph atlas keeps the UI fonts and the 12-dot grid independent.
use eframe::egui::{
    FontData, FontDefinitions, FontFamily, FontId,
    epaint::text::{Fonts, TextOptions},
};

const JAPANESE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fusion-ja.ttf"));
const CHINESE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fusion-zh_hans.ttf"));

pub fn options() -> TextOptions {
    TextOptions {
        font_hinting: false,
        subpixel_binning: false,
        ..TextOptions::default()
    }
}

pub fn atlas() -> Fonts {
    let mut defs = FontDefinitions::default();
    for (key, bytes) in [
        ("Noto", crate::theme::NOTO_SANS_CJK_SC),
        ("Fusion JP", JAPANESE),
        ("Fusion SC", CHINESE),
    ] {
        defs.font_data
            .insert(key.into(), FontData::from_static(bytes).into());
        let mut list = vec![key.to_owned()];
        if key != "Noto" {
            list.push("Noto".into());
        }
        list.push("Hack".into());
        defs.families.insert(FontFamily::Name(key.into()), list);
    }
    Fonts::new(options(), defs)
}
pub fn face(pixel: bool, japanese: bool) -> FontId {
    let key = if !pixel {
        "Noto"
    } else if japanese {
        "Fusion JP"
    } else {
        "Fusion SC"
    };
    FontId::new(if pixel { 12. } else { 48. }, FontFamily::Name(key.into()))
}
pub fn japanese(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c,'\u{3040}'..='\u{30ff}'|'\u{ff66}'..='\u{ff9f}'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_fonts_share_the_native_pixel_grid_and_have_symbol_fallbacks() {
        let mut fonts = atlas();
        let mut view = fonts.with_pixels_per_point(1.0);
        for sample in ["新しい日々", "音乐世界", "한글"] {
            let id = face(true, japanese(sample));
            // has_glyph reports false for the entire face containing the
            // replacement character in epaint 0.36. Check actual advances.
            for c in sample.chars().chain("∶≒".chars()) {
                assert!(view.glyph_width(&id, c) > 0., "{c}");
            }
            assert!((view.glyph_width(&id, '中') - 12.).abs() < 0.01);
        }
    }
}
