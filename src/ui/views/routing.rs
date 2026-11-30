use eframe::egui;

use crate::model::{INPUT_BUFFER_PRESETS, OUTPUT_BUFFER_PRESETS};
use crate::ui::SoundboardApp;
use crate::ui::theme::{self, M3Palette, TYPE_BODY_SM, TYPE_LABEL_SM, TYPE_TITLE_MD};

impl SoundboardApp {
    pub(in crate::ui) fn render_routing_window(
        &mut self,
        ctx: &egui::Context,
        palette: &M3Palette,
    ) {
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

        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let max_h = (avail.height() - 56.0).max(120.0);

        egui::Window::new("Audio Routing & Passthrough")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .frame(theme::modal_frame(palette))
            .default_width(440.0_f32.min(max_w))
            .max_width(max_w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .show(ui, |ui| {
                        theme::overline_label(
                            ui,
                            "WINDOW · MULTI-OUTPUT & MIC PASSTHROUGH",
                            palette,
                        );
                        ui.add_space(4.0);

                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Multi-Output Playback")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(4.0);

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Primary Output:");
                                let primary_label = next_primary
                                    .as_deref()
                                    .or(self.active_output_device.as_deref())
                                    .unwrap_or("System Default");
                                egui::ComboBox::from_id_salt("routing_primary_output")
                                    .selected_text(primary_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut next_primary,
                                            None,
                                            "System Default",
                                        );
                                        for dev in &self.available_devices {
                                            ui.selectable_value(
                                                &mut next_primary,
                                                Some(dev.clone()),
                                                dev,
                                            );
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
                                ui.label(
                                    egui::RichText::new("No additional output devices detected.")
                                        .size(TYPE_LABEL_SM)
                                        .color(palette.on_surface_variant),
                                );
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

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Output Buffer Size:");
                                let buf_label = next_output_buf
                                    .map(|f| format!("{f} frames"))
                                    .unwrap_or_else(|| "Auto (Default)".to_string());
                                egui::ComboBox::from_id_salt("routing_output_buffer")
                                    .selected_text(buf_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut next_output_buf,
                                            None,
                                            "Auto (Default)",
                                        );
                                        for &frames in OUTPUT_BUFFER_PRESETS {
                                            ui.selectable_value(
                                                &mut next_output_buf,
                                                Some(frames),
                                                format!("{frames} frames"),
                                            );
                                        }
                                    });
                            });
                            ui.label(
                                egui::RichText::new(
                                    "Note: Multiple OS output streams run on independent hardware clocks and may drift slightly.",
                                )
                                .size(TYPE_LABEL_SM)
                                .color(palette.on_surface_variant),
                            );
                        });

                        ui.add_space(8.0);

                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Mic Input Passthrough")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(4.0);

                            ui.horizontal_wrapped(|ui| {
                                theme::m3_switch(ui, &mut next_pt_enabled, palette);
                                ui.label("Enable Passthrough");
                                ui.add_space(8.0);
                                theme::m3_switch(ui, &mut next_pt_muted, palette);
                                ui.label("Mute Mic");
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Input Device:");
                                let in_label = next_pt_input
                                    .as_deref()
                                    .or(self.passthrough_active_input.as_deref())
                                    .unwrap_or("System Default");
                                egui::ComboBox::from_id_salt("routing_pt_input")
                                    .selected_text(in_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut next_pt_input,
                                            None,
                                            "System Default",
                                        );
                                        for dev in &self.available_input_devices {
                                            ui.selectable_value(
                                                &mut next_pt_input,
                                                Some(dev.clone()),
                                                dev,
                                            );
                                        }
                                    });
                            });

                            ui.label("Target Output Devices:");
                            ui.label(
                                egui::RichText::new(
                                    "When none selected, follows Soundboard outputs.",
                                )
                                .size(TYPE_LABEL_SM)
                                .color(palette.on_surface_variant),
                            );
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

                            let primary_resolved = self
                                .config
                                .audio
                                .output_device
                                .as_deref()
                                .or(self.active_output_device.as_deref());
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
                                ui.label(
                                    egui::RichText::new(
                                        "Caution: Routing live mic to your primary speakers can cause audio feedback.",
                                    )
                                    .size(TYPE_BODY_SM)
                                    .color(palette.warning),
                                );
                            }

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Input Buffer Size:");
                                let buf_label = next_pt_buf
                                    .map(|f| format!("{f} frames"))
                                    .unwrap_or_else(|| "Auto (Default)".to_string());
                                egui::ComboBox::from_id_salt("routing_pt_buffer")
                                    .selected_text(buf_label)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut next_pt_buf,
                                            None,
                                            "Auto (Default)",
                                        );
                                        for &frames in INPUT_BUFFER_PRESETS {
                                            ui.selectable_value(
                                                &mut next_pt_buf,
                                                Some(frames),
                                                format!("{frames} frames"),
                                            );
                                        }
                                    });
                            });

                            let vol_resp = ui
                                .horizontal_wrapped(|ui| {
                                    ui.label("Passthrough Volume:");
                                    theme::m3_capsule_slider(
                                        ui,
                                        &mut next_pt_vol,
                                        0.0..=1.0,
                                        150.0,
                                        22.0,
                                        palette,
                                    )
                                })
                                .inner;
                            if vol_resp.drag_stopped()
                                || (vol_resp.changed() && !vol_resp.dragged())
                            {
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
                            ui.label(
                                egui::RichText::new(format!(
                                    "Passthrough Status: {status} | Input: {in_str} | Outputs: {out_str}"
                                ))
                                .size(TYPE_LABEL_SM)
                                .color(palette.on_surface_variant),
                            );
                        });
                    });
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
