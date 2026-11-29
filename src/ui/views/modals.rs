use eframe::egui;

use crate::model::{MAX_PAGE_GRID_DIM, MIN_PAGE_GRID_DIM};
use crate::ui::{HotkeyCaptureTarget, SoundboardApp};

impl SoundboardApp {
    pub(in crate::ui) fn render_slot_editor_modal(&mut self, ui: &mut egui::Ui) {
        let Some(mut editor) = self.slot_editor.take() else {
            return;
        };

        let mut keep_open = true;
        let mut save_requested = false;
        let mut clear_requested = false;

        egui::Window::new("Edit Sound Slot")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Label:");
                    ui.text_edit_singleline(&mut editor.label);
                });

                ui.horizontal(|ui| {
                    ui.label("Audio File:");
                    ui.text_edit_singleline(&mut editor.audio_path_text);
                    if ui.button("Browse...").clicked()
                        && let Some(path) = Self::pick_audio_file()
                    {
                        editor.audio_path_text = path.to_string_lossy().into_owned();
                    }
                    if ui.button("Clear").clicked() {
                        editor.audio_path_text.clear();
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Global Hotkey:");
                    ui.text_edit_singleline(&mut editor.hotkey_text);
                    let listening = self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotGlobal);
                    if ui
                        .button(if listening { "Listening..." } else { "Record" })
                        .clicked()
                    {
                        ui.ctx().memory_mut(|m| {
                            if let Some(id) = m.focused() {
                                m.surrender_focus(id);
                            }
                        });
                        self.capturing_hotkey = if listening {
                            None
                        } else {
                            Some(HotkeyCaptureTarget::SlotGlobal)
                        };
                    }
                    if ui.button("Clear").clicked() {
                        editor.hotkey_text.clear();
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Local Hotkey:");
                    ui.text_edit_singleline(&mut editor.local_hotkey_text);
                    let listening = self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotLocal);
                    if ui
                        .button(if listening { "Listening..." } else { "Record" })
                        .clicked()
                    {
                        ui.ctx().memory_mut(|m| {
                            if let Some(id) = m.focused() {
                                m.surrender_focus(id);
                            }
                        });
                        self.capturing_hotkey = if listening {
                            None
                        } else {
                            Some(HotkeyCaptureTarget::SlotLocal)
                        };
                    }
                    if ui.button("Clear").clicked() {
                        editor.local_hotkey_text.clear();
                    }
                });

                ui.small(
                    "Supports Backspace, Insert, Delete, Numpad0..9 (distinct from 0..9), etc.",
                );

                ui.add(
                    egui::Slider::new(&mut editor.volume, 0.0..=1.0)
                        .text("Volume")
                        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32)),
                );

                ui.checkbox(&mut editor.looped, "Loop playback");
                ui.checkbox(&mut editor.stop_others_on_play, "Stop other sounds on play");

                let mut trigger_candidates: Vec<(String, String)> = Vec::new();
                for p in &self.config.pages {
                    for s in &p.slots {
                        if editor.slot_id.as_deref() != Some(s.id.as_str()) {
                            trigger_candidates
                                .push((s.id.clone(), format!("{} / {}", p.name, s.label)));
                        }
                    }
                }
                let selected_trigger_text = editor
                    .trigger_slot_id
                    .as_deref()
                    .and_then(|id| {
                        trigger_candidates
                            .iter()
                            .find(|(cid, _)| cid == id)
                            .map(|(_, label)| label.clone())
                            .or_else(|| Some(id.to_string()))
                    })
                    .unwrap_or_else(|| "None".to_string());
                ui.horizontal(|ui| {
                    ui.label("Trigger another sound:");
                    egui::ComboBox::from_id_salt("trigger_slot_combo")
                        .selected_text(selected_trigger_text)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut editor.trigger_slot_id, None, "None");
                            for (id, label) in &trigger_candidates {
                                ui.selectable_value(
                                    &mut editor.trigger_slot_id,
                                    Some(id.clone()),
                                    label,
                                );
                            }
                        });
                });

                ui.horizontal(|ui| {
                    ui.label("Pad Color:");
                    match &mut editor.color {
                        Some(rgba) => {
                            ui.color_edit_button_srgba_unmultiplied(rgba);
                            if ui.button("Reset").clicked() {
                                editor.color = None;
                            }
                        }
                        None => {
                            if ui.button("Set Color").clicked() {
                                editor.color = Some([70, 130, 180, 255]);
                            }
                        }
                    }
                });

                if let Some(err) = &editor.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_requested = true;
                    }
                    if editor.slot_id.is_some() && ui.button("Clear Slot").clicked() {
                        clear_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if clear_requested {
            self.clear_slot_at(editor.page_index, editor.cell_index);
            return;
        }
        if save_requested {
            self.slot_editor = Some(editor);
            let _ = self.save_slot_editor();
            return;
        }
        if keep_open {
            self.slot_editor = Some(editor);
        } else if matches!(
            self.capturing_hotkey,
            Some(HotkeyCaptureTarget::SlotGlobal | HotkeyCaptureTarget::SlotLocal)
        ) {
            self.capturing_hotkey = None;
        }
    }

    pub(in crate::ui) fn render_page_settings_modal(&mut self, ui: &mut egui::Ui) {
        let Some(mut ps) = self.page_settings.take() else {
            return;
        };

        let mut keep_open = true;
        let mut apply_requested = false;
        let mut delete_requested = false;

        egui::Window::new("Page Settings")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    ui.text_edit_singleline(&mut ps.name);
                });
                ui.horizontal(|ui| {
                    ui.label("Rows:");
                    ui.add(
                        egui::DragValue::new(&mut ps.rows)
                            .range(MIN_PAGE_GRID_DIM..=MAX_PAGE_GRID_DIM),
                    );
                    ui.label("Cols:");
                    ui.add(
                        egui::DragValue::new(&mut ps.cols)
                            .range(MIN_PAGE_GRID_DIM..=MAX_PAGE_GRID_DIM),
                    );
                });

                if let Some(err) = &ps.error {
                    ui.colored_label(egui::Color32::LIGHT_RED, err);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply_requested = true;
                    }
                    if ui.button("Delete Page").clicked() {
                        delete_requested = true;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if delete_requested {
            self.remove_page(ps.page_index);
            return;
        }
        if apply_requested {
            match self.update_page(ps.page_index, &ps.name, ps.rows, ps.cols) {
                Ok(()) => return,
                Err(err) => {
                    ps.error = Some(err);
                    self.page_settings = Some(ps);
                    return;
                }
            }
        }
        if keep_open {
            self.page_settings = Some(ps);
        }
    }
}
