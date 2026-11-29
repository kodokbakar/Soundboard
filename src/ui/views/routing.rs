use eframe::egui;

use crate::model::{INPUT_BUFFER_PRESETS, OUTPUT_BUFFER_PRESETS};
use crate::ui::SoundboardApp;

impl SoundboardApp {
    pub(in crate::ui) fn render_routing_window(&mut self, ctx: &egui::Context) {
        if !self.routing_window_open {
            return;
        }

        let mut open = self.routing_window_open;
        let mut next_primary = self.config.audio.output_device.clone();
        let mut toggle_extra: Option<String> = None;
        let mut next_output_buf = self.config.audio.output_buffer_frames;
        let mut next_pt_enabled = self.config.audio.passthrough.enabled;
        let mut next_pt_muted = self.config.audio.passthrough.muted;
        let mut next_pt_input = self.config.audio.passthrough.input_device.clone();
        let mut toggle_pt_output: Option<String> = None;
        let mut next_pt_buf = self.config.audio.passthrough.buffer_frames;
        let mut next_pt_vol = self.config.audio.passthrough.volume;
        let mut pt_vol_commit = false;
        let mut pt_vol_changed = false;

        egui::Window::new("Audio Routing & Passthrough")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.heading("Multi-Output Playback");
                ui.horizontal(|ui| {
                    ui.label("Primary Output:");
                    let primary_label = next_primary
                        .as_deref()
                        .or(self.active_output_device.as_deref())
                        .unwrap_or("System Default");
                    egui::ComboBox::from_id_salt("routing_primary_output")
                        .selected_text(primary_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_primary, None, "System Default");
                            for dev in &self.available_devices {
                                ui.selectable_value(&mut next_primary, Some(dev.clone()), dev);
                            }
                        });
                });

                ui.label("Additional Outputs:");
                let primary_resolved = self
                    .config
                    .audio
                    .output_device
                    .as_deref()
                    .or(self.active_output_device.as_deref());
                let other_outputs: Vec<String> = self
                    .available_devices
                    .iter()
                    .filter(|d| primary_resolved != Some(d.as_str()))
                    .cloned()
                    .collect();
                if other_outputs.is_empty() {
                    ui.small("No additional output devices detected.");
                } else {
                    for dev in &other_outputs {
                        let mut checked = self
                            .config
                            .audio
                            .extra_output_devices
                            .iter()
                            .any(|d| d == dev);
                        if ui.checkbox(&mut checked, dev).changed() {
                            toggle_extra = Some(dev.clone());
                        }
                    }
                }

                ui.horizontal(|ui| {
                    ui.label("Output Buffer Size:");
                    let buf_label = next_output_buf
                        .map(|f| format!("{f} frames"))
                        .unwrap_or_else(|| "Auto (Default)".to_string());
                    egui::ComboBox::from_id_salt("routing_output_buffer")
                        .selected_text(buf_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_output_buf, None, "Auto (Default)");
                            for &frames in OUTPUT_BUFFER_PRESETS {
                                ui.selectable_value(
                                    &mut next_output_buf,
                                    Some(frames),
                                    format!("{frames} frames"),
                                );
                            }
                        });
                });
                ui.small("Note: Multiple OS output streams run on independent hardware clocks and may drift slightly.");

                ui.separator();
                ui.heading("Mic Input Passthrough");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut next_pt_enabled, "Enable Passthrough");
                    ui.checkbox(&mut next_pt_muted, "Mute Mic");
                });

                ui.horizontal(|ui| {
                    ui.label("Input Device:");
                    let in_label = next_pt_input
                        .as_deref()
                        .or(self.passthrough_active_input.as_deref())
                        .unwrap_or("System Default");
                    egui::ComboBox::from_id_salt("routing_pt_input")
                        .selected_text(in_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_pt_input, None, "System Default");
                            for dev in &self.available_input_devices {
                                ui.selectable_value(&mut next_pt_input, Some(dev.clone()), dev);
                            }
                        });
                });

                ui.label("Target Output Devices:");
                ui.small("When none selected, follows Soundboard outputs.");
                for dev in &self.available_devices {
                    let mut checked = self
                        .config
                        .audio
                        .passthrough
                        .output_devices
                        .iter()
                        .any(|d| d == dev);
                    if ui.checkbox(&mut checked, dev).changed() {
                        toggle_pt_output = Some(dev.clone());
                    }
                }

                let routing_to_primary = next_pt_enabled
                    && !next_pt_muted
                    && (self.config.audio.passthrough.output_devices.is_empty()
                        || primary_resolved.is_some_and(|p| {
                            self.config
                                .audio
                                .passthrough
                                .output_devices
                                .iter()
                                .any(|d| d == p)
                        }));
                if routing_to_primary {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "Caution: Routing live mic to your primary speakers can cause audio feedback.",
                    );
                }

                ui.horizontal(|ui| {
                    ui.label("Input Buffer Size:");
                    let buf_label = next_pt_buf
                        .map(|f| format!("{f} frames"))
                        .unwrap_or_else(|| "Auto (Default)".to_string());
                    egui::ComboBox::from_id_salt("routing_pt_buffer")
                        .selected_text(buf_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut next_pt_buf, None, "Auto (Default)");
                            for &frames in INPUT_BUFFER_PRESETS {
                                ui.selectable_value(
                                    &mut next_pt_buf,
                                    Some(frames),
                                    format!("{frames} frames"),
                                );
                            }
                        });
                });

                let vol_resp = ui.add(
                    egui::Slider::new(&mut next_pt_vol, 0.0..=1.0)
                        .text("Passthrough Volume")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );
                if vol_resp.drag_stopped() || (vol_resp.changed() && !vol_resp.dragged()) {
                    pt_vol_commit = true;
                } else if vol_resp.changed() {
                    pt_vol_changed = true;
                }

                ui.separator();
                let status = if self.passthrough_active {
                    "Active"
                } else {
                    "Inactive"
                };
                let in_str = self
                    .passthrough_active_input
                    .as_deref()
                    .unwrap_or("None");
                let out_str = if self.passthrough_active_outputs.is_empty() {
                    "None".to_string()
                } else {
                    self.passthrough_active_outputs.join(", ")
                };
                ui.small(format!(
                    "Passthrough Status: {status} | Input: {in_str} | Outputs: {out_str}"
                ));
            });

        self.routing_window_open = open;

        if next_primary != self.config.audio.output_device {
            self.select_output_device(next_primary);
        }
        if let Some(dev) = toggle_extra {
            self.toggle_extra_output_device(&dev);
        }
        if next_output_buf != self.config.audio.output_buffer_frames {
            self.set_output_buffer_frames(next_output_buf);
        }
        if next_pt_enabled != self.config.audio.passthrough.enabled {
            self.set_passthrough_enabled(next_pt_enabled);
        }
        if next_pt_muted != self.config.audio.passthrough.muted {
            self.set_passthrough_muted(next_pt_muted);
        }
        if next_pt_input != self.config.audio.passthrough.input_device {
            self.set_passthrough_input_device(next_pt_input);
        }
        if let Some(dev) = toggle_pt_output {
            self.toggle_passthrough_output_device(&dev);
        }
        if next_pt_buf != self.config.audio.passthrough.buffer_frames {
            self.set_passthrough_buffer_frames(next_pt_buf);
        }
        if pt_vol_commit {
            self.set_passthrough_volume(next_pt_vol, true);
        } else if pt_vol_changed {
            self.set_passthrough_volume(next_pt_vol, false);
        }
    }
}
