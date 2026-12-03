use std::sync::Arc;

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontTweak};

/// Installs Soundboard's fonts before the context runs its first UI pass.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    let proportional = "Soundboard Proportional";
    let monospace = "Soundboard Mono";
    let symbols = "Soundboard Symbols";

    for (name, bytes, scale) in [
        (
            proportional,
            include_bytes!("../../assets/fonts/SoundboardProportional.ttf").as_slice(),
            1.0,
        ),
        (
            monospace,
            include_bytes!("../../assets/fonts/SoundboardMono.ttf").as_slice(),
            1.0,
        ),
        (
            symbols,
            include_bytes!("../../assets/fonts/SoundboardSymbols.ttf").as_slice(),
            0.81,
        ),
    ] {
        let font = FontData::from_static(bytes).tweak(FontTweak {
            scale,
            ..Default::default()
        });
        fonts.font_data.insert(name.to_owned(), Arc::new(font));
    }

    fonts.families.insert(
        FontFamily::Proportional,
        [proportional, symbols].map(str::to_owned).into(),
    );
    fonts.families.insert(
        FontFamily::Monospace,
        [monospace, proportional, symbols].map(str::to_owned).into(),
    );
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_cover_pad_labels_and_hotkeys_on_first_pass() {
        let ctx = egui::Context::default();
        configure_fonts(&ctx);

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.ctx().fonts_mut(|fonts| {
                let label = egui::FontId::proportional(14.0);
                assert!(fonts.has_glyphs(&label, "Café Ångström Μουσική Звук — 🎵 🎧"));

                let hotkey = egui::FontId::monospace(14.0);
                assert!(fonts.has_glyphs(&hotkey, "Ctrl+NumPad9"));
                let wide = fonts.glyph_width(&hotkey, 'W');
                let narrow = fonts.glyph_width(&hotkey, 'i');
                assert!(wide > 0.0 && (wide - narrow).abs() < f32::EPSILON);
            });
        });
        output.textures_delta.clear();
    }
}
