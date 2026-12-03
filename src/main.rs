#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use soundboard_kb::config::load_startup_config;
use soundboard_kb::ui::{SoundboardApp, build_native_options, configure_fonts};

fn main() -> eframe::Result {
    let (config, config_path, config_warning) = load_startup_config();
    let options = build_native_options(config.window.as_ref());
    eframe::run_native(
        "Soundboard",
        options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            let mut app = SoundboardApp::from_loaded_startup(config, config_path, config_warning);
            app.attach_egui_ctx(cc.egui_ctx.clone());
            Ok(app.into_native_app())
        }),
    )
}
