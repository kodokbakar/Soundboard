use eframe::egui;

use crate::ui::{HotkeyCaptureTarget, SoundboardApp};

impl SoundboardApp {
    pub(in crate::ui) fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Silence (Stop All)").clicked() {
                    self.silence_all();
                }

                ui.separator();

                ui.label("Output:");
                let mut selected_device = self.config.audio.output_device.clone();
                let selected_label = selected_device
                    .as_deref()
                    .or(self.active_output_device.as_deref())
                    .unwrap_or("System Default");

                egui::ComboBox::from_id_salt("output_device")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut selected_device, None, "System Default");
                        for device in &self.available_devices {
                            ui.selectable_value(
                                &mut selected_device,
                                Some(device.clone()),
                                device.as_str(),
                            );
                        }
                    });

                if selected_device != self.config.audio.output_device {
                    self.select_output_device(selected_device);
                }

                if ui.button("Refresh").clicked() {
                    self.refresh_devices();
                }

                let extra_count = self.config.audio.extra_output_devices.len();
                let routing_label = if extra_count > 0 {
                    format!("Routing (+{extra_count})")
                } else {
                    "Routing".to_string()
                };
                if ui
                    .selectable_label(self.routing_window_open, routing_label)
                    .clicked()
                {
                    self.routing_window_open = !self.routing_window_open;
                }

                if self.config.audio.passthrough.enabled {
                    let muted = self.config.audio.passthrough.muted;
                    let mic_label = if muted { "Mic: Muted" } else { "Mic: Live" };
                    if ui.selectable_label(!muted, mic_label).clicked() {
                        self.set_passthrough_muted(!muted);
                    }
                }

                ui.separator();

                let mut vol = self.config.audio.master_volume;
                let resp = ui.add(
                    egui::Slider::new(&mut vol, 0.0..=1.0)
                        .text("Master")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );
                if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                    self.set_master_volume(vol, true);
                } else if resp.changed() {
                    self.set_master_volume(vol, false);
                }

                ui.separator();

                let search_id = egui::Id::unique("quick_search_input");
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .id(search_id)
                        .desired_width(150.0)
                        .hint_text("Search (Ctrl+F)"),
                );
                if search_resp.changed() {
                    self.selected_search_index = 0;
                }
                if self.focus_search_requested {
                    search_resp.request_focus();
                    self.focus_search_requested = false;
                }
                if !self.search_query.is_empty() && ui.small_button("×").clicked() {
                    self.clear_search();
                }

                ui.separator();

                ui.label("Global Silence:");
                let global_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.silence_hotkey_text)
                        .id(egui::Id::unique("global_silence_hotkey_input"))
                        .desired_width(85.0)
                        .hint_text("e.g. Ctrl+F12"),
                );
                let global_listening =
                    self.capturing_hotkey == Some(HotkeyCaptureTarget::GlobalSilence);
                if ui
                    .small_button(if global_listening {
                        "Listening..."
                    } else {
                        "Record"
                    })
                    .clicked()
                {
                    ui.ctx().memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.capturing_hotkey = if global_listening {
                        None
                    } else {
                        Some(HotkeyCaptureTarget::GlobalSilence)
                    };
                }
                let global_enter =
                    global_resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                if ui.small_button("Set").clicked() || global_enter {
                    let text = self.silence_hotkey_text.clone();
                    if let Err(err) = self.set_silence_hotkey(Some(&text)) {
                        self.hotkey_warnings.push(err);
                    }
                    ui.ctx().memory_mut(|m| m.surrender_focus(global_resp.id));
                }
                if self.config.silence_hotkey.is_some() && ui.small_button("Clear").clicked() {
                    let _ = self.set_silence_hotkey(None);
                }

                ui.separator();

                ui.label("Local Silence:");
                let local_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.silence_local_hotkey_text)
                        .id(egui::Id::unique("local_silence_hotkey_input"))
                        .desired_width(85.0)
                        .hint_text("e.g. Escape"),
                );
                let local_listening =
                    self.capturing_hotkey == Some(HotkeyCaptureTarget::LocalSilence);
                if ui
                    .small_button(if local_listening {
                        "Listening..."
                    } else {
                        "Record"
                    })
                    .clicked()
                {
                    ui.ctx().memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.capturing_hotkey = if local_listening {
                        None
                    } else {
                        Some(HotkeyCaptureTarget::LocalSilence)
                    };
                }
                let local_enter =
                    local_resp.lost_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter));
                if ui.small_button("Set").clicked() || local_enter {
                    let text = self.silence_local_hotkey_text.clone();
                    if let Err(err) = self.set_silence_local_hotkey(Some(&text)) {
                        self.hotkey_warnings.push(err);
                    }
                    ui.ctx().memory_mut(|m| m.surrender_focus(local_resp.id));
                }
                if self.config.silence_local_hotkey.is_some() && ui.small_button("Clear").clicked()
                {
                    let _ = self.set_silence_local_hotkey(None);
                }

                ui.separator();

                if ui.button("Export...").clicked()
                    && let Some(path) = Self::pick_json_export_file()
                {
                    let _ = self.export_config_to_path(&path);
                }
                if ui.button("Import...").clicked()
                    && let Some(path) = Self::pick_json_import_file()
                {
                    let _ = self.request_import_config(path);
                }
            });

            if !self.missing_audio_slots.is_empty() && !self.missing_banner_dismissed {
                let missing_count = self.missing_audio_slots.len();
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        format!("{missing_count} sound file(s) could not be found on disk."),
                    );
                    if ui.small_button("Locate Folder...").clicked()
                        && let Some(folder) = Self::pick_folder()
                    {
                        let _ = self.relocate_missing_in_folder(&folder);
                    }
                    if ui.small_button("Manage...").clicked() {
                        self.missing_files_modal_open = true;
                    }
                    if ui.small_button("Dismiss").clicked() {
                        self.missing_banner_dismissed = true;
                    }
                });
            }

            if let Some(status) = self.relocation_status.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_GREEN, status);
                    if ui.small_button("Dismiss").clicked() {
                        self.relocation_status = None;
                    }
                });
            }

            if let Some(warning) = self.config_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.config_warning = None;
                    }
                });
            }

            if !self.hotkey_warnings.is_empty() {
                let warnings = self.hotkey_warnings.clone();
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warnings.join(" | "));
                    if ui.small_button("Dismiss").clicked() {
                        self.hotkey_warnings.clear();
                    }
                });
            }

            if let Some(warning) = self.audio_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.audio_warning = None;
                    }
                });
            }

            if let Some(warning) = self.passthrough_warning.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::YELLOW, warning);
                    if ui.small_button("Dismiss").clicked() {
                        self.passthrough_warning = None;
                    }
                });
            }

            if let Some(err) = self.passthrough_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                    if ui.small_button("Dismiss").clicked() {
                        self.passthrough_error = None;
                    }
                });
            }

            if let Some(err) = self.audio_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                    if ui.small_button("Dismiss").clicked() {
                        self.audio_error = None;
                    }
                });
            }
        });
    }

    pub(in crate::ui) fn render_quick_search_results(&mut self, ui: &mut egui::Ui) {
        if self.search_query.trim().is_empty() {
            return;
        }
        let matches = self.search_matches();
        let selected_idx = if matches.is_empty() {
            0
        } else {
            self.selected_search_index.min(matches.len() - 1)
        };
        let mut clicked_slot: Option<String> = None;

        egui::Panel::top("quick_search_results").show(ui, |ui| {
            if matches.is_empty() {
                ui.label("No matching sounds.");
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (idx, m) in matches.iter().take(8).enumerate() {
                    let mut text = format!("{} ({})", m.label, m.page_name);
                    if let Some(hk) = &m.global_hotkey {
                        text.push_str(&format!(" [G: {hk}]"));
                    }
                    if let Some(lhk) = &m.local_hotkey {
                        text.push_str(&format!(" [L: {lhk}]"));
                    }
                    if !m.has_audio {
                        text.push_str(" [NO FILE]");
                    }
                    if ui.selectable_label(idx == selected_idx, text).clicked() {
                        clicked_slot = Some(m.slot_id.clone());
                    }
                }
            });
        });

        if let Some(slot_id) = clicked_slot {
            self.play_slot(&slot_id);
            self.clear_search();
        }
    }

    pub(in crate::ui) fn render_page_tabs(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("page_tabs").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (idx, page) in self.config.pages.iter().enumerate() {
                    if ui
                        .selectable_label(self.active_page_index == idx, &page.name)
                        .clicked()
                    {
                        self.active_page_index = idx;
                    }
                }

                if ui.button("+ Add Page").clicked() {
                    self.add_page(None);
                }

                if !self.config.pages.is_empty() && ui.button("Page Settings").clicked() {
                    self.open_page_settings(self.active_page_index);
                }
            });
        });
    }
}
