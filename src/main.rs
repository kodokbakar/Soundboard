#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use soundboard_kb::config::load_startup_config;
use soundboard_kb::ui::{SoundboardApp, build_native_options};

fn main() -> eframe::Result {
    let (config, config_path, config_warning) = load_startup_config();
    let options = build_native_options(config.window.as_ref());
    eframe::run_native(
        "Soundboard",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(SoundboardApp::from_loaded_startup(
                config,
                config_path,
                config_warning,
            )))
        }),
    )
}
