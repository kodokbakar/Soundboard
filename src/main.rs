use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use soundboard_kb::audio::{AudioEngine, AudioEvent};
use soundboard_kb::config::load_startup_config;
use soundboard_kb::model::AppConfig;

#[derive(Default)]
struct SoundboardApp {
    config: AppConfig,
    #[allow(dead_code)]
    config_path: Option<PathBuf>,
    config_warning: Option<String>,
    audio: Option<AudioEngine>,
    available_devices: Vec<String>,
    active_output_device: Option<String>,
    playing_slots: HashSet<String>,
    audio_error: Option<String>,
}

impl SoundboardApp {
    fn from_startup() -> Self {
        let (config, config_path, config_warning) = load_startup_config();
        let active_output_device = config.audio.output_device.clone();
        let audio = Some(AudioEngine::spawn(
            config.audio.output_device.clone(),
            config.audio.master_volume,
        ));
        Self {
            config,
            config_path,
            config_warning,
            audio,
            available_devices: Vec::new(),
            active_output_device,
            playing_slots: HashSet::new(),
            audio_error: None,
        }
    }

    fn poll_audio_events(&mut self) {
        let Some(audio) = &self.audio else {
            return;
        };
        while let Some(event) = audio.try_recv_event() {
            match event {
                AudioEvent::DevicesUpdated {
                    devices,
                    active_device,
                } => {
                    self.available_devices = devices;
                    self.active_output_device = active_device;
                }
                AudioEvent::OutputDeviceChanged {
                    active,
                    fallback_reason,
                    ..
                } => {
                    self.active_output_device = active;
                    self.audio_error = fallback_reason;
                }
                AudioEvent::PlaybackStarted { slot_id, .. } => {
                    self.playing_slots.insert(slot_id);
                    self.audio_error = None;
                }
                AudioEvent::PlaybackPaused { .. } | AudioEvent::PlaybackResumed { .. } => {}
                AudioEvent::PlaybackStopped { slot_id } => {
                    self.playing_slots.remove(&slot_id);
                }
                AudioEvent::PlaybackError { message, .. } => {
                    self.audio_error = Some(message);
                }
            }
        }
    }
}

impl eframe::App for SoundboardApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_audio_events();
        if !self.playing_slots.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Soundboard");
            ui.label(format!(
                "Pages: {} | Sound slots: {}",
                self.config.pages.len(),
                self.config.total_slots()
            ));
            ui.label(format!(
                "Output: {} | Devices: {} | Master: {}% | Playing: {}",
                self.active_output_device.as_deref().unwrap_or("None"),
                self.available_devices.len(),
                (self.config.audio.master_volume * 100.0).round() as u32,
                self.playing_slots.len()
            ));
            if let Some(warning) = &self.config_warning {
                ui.colored_label(egui::Color32::YELLOW, warning);
            }
            if let Some(err) = &self.audio_error {
                ui.colored_label(egui::Color32::LIGHT_RED, err);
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
        assert!(app.audio.is_none());
        assert!(app.available_devices.is_empty());
        assert_eq!(app.active_output_device, None);
        assert!(app.playing_slots.is_empty());
        assert_eq!(app.audio_error, None);
    }
}
