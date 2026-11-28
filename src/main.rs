use std::path::PathBuf;

use eframe::egui;
use soundboard_kb::config::load_startup_config;
use soundboard_kb::model::AppConfig;

#[derive(Default)]
struct SoundboardApp {
    config: AppConfig,
    #[allow(dead_code)]
    config_path: Option<PathBuf>,
    config_warning: Option<String>,
}

impl SoundboardApp {
    fn from_startup() -> Self {
        let (config, config_path, config_warning) = load_startup_config();
        Self {
            config,
            config_path,
            config_warning,
        }
    }
}

impl eframe::App for SoundboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Soundboard");
            ui.label(format!(
                "Pages: {} | Sound slots: {}",
                self.config.pages.len(),
                self.config.total_slots()
            ));
            if let Some(warning) = &self.config_warning {
                ui.colored_label(egui::Color32::YELLOW, warning);
            }
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Soundboard",
        options,
        Box::new(|_cc| Ok(Box::new(SoundboardApp::from_startup()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_initializes() {
        let app = SoundboardApp::default();
        assert_eq!(app.config, AppConfig::default());
        assert_eq!(app.config_path, None);
        assert_eq!(app.config_warning, None);
    }
}
