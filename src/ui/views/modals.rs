use eframe::egui;

use crate::model::{MAX_PAGE_GRID_DIM, MIN_PAGE_GRID_DIM};
use crate::ui::theme::{self, M3Palette, SHAPE_MD, TYPE_BODY_SM, TYPE_LABEL_SM};
use crate::ui::{HotkeyCaptureTarget, PendingConfirmation, SoundboardApp};

impl SoundboardApp {
    pub(in crate::ui) fn render_slot_editor_modal(
        &mut self,
        ui: &mut egui::Ui,
        palette: &M3Palette,
    ) {
        let Some(mut editor) = self.slot_editor.take() else {
            return;
        };

        let mut keep_open = true;
        let mut save_requested = false;
        let mut clear_requested = false;
        let ctx = ui.ctx();
        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let max_h = (avail.height() - 56.0).max(120.0);

        egui::Window::new("Edit Sound Slot")
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame(palette))
            .max_width(max_w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .show(ui, |ui| {
                        theme::overline_label(
                            ui,
                            &format!("MODAL · EDIT SOUND SLOT #{}", editor.cell_index + 1),
                            palette,
                        );
                        ui.add_space(4.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Label:");
                            ui.text_edit_singleline(&mut editor.label);
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Audio File:");
                            ui.text_edit_singleline(&mut editor.audio_path_text);
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Browse...").size(TYPE_LABEL_SM),
                                palette.surface_container_high,
                                palette.on_surface,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                                && let Some(path) = Self::pick_audio_file()
                            {
                                editor.audio_path_text = path.to_string_lossy().into_owned();
                            }
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Clear").size(TYPE_LABEL_SM),
                                palette.surface_container_high,
                                palette.on_surface,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                editor.audio_path_text.clear();
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Global Hotkey:");
                            ui.text_edit_singleline(&mut editor.hotkey_text);
                            let listening =
                                self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotGlobal);
                            let (rec_label, rec_fill, rec_fg, rec_stroke) = if listening {
                                (
                                    "Listening...",
                                    palette.primary_container,
                                    palette.on_primary_container,
                                    egui::Stroke::new(1.0, palette.primary),
                                )
                            } else {
                                (
                                    "Record",
                                    palette.surface_container_high,
                                    palette.on_surface,
                                    egui::Stroke::new(1.0, palette.outline_variant),
                                )
                            };
                            if theme::pill_button(
                                ui,
                                egui::RichText::new(rec_label).size(TYPE_LABEL_SM),
                                rec_fill,
                                rec_fg,
                                rec_stroke,
                            )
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
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Clear").size(TYPE_LABEL_SM),
                                palette.surface_container_high,
                                palette.on_surface,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                editor.hotkey_text.clear();
                            }
                        });

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Local Hotkey:");
                            ui.text_edit_singleline(&mut editor.local_hotkey_text);
                            let listening =
                                self.capturing_hotkey == Some(HotkeyCaptureTarget::SlotLocal);
                            let (rec_label, rec_fill, rec_fg, rec_stroke) = if listening {
                                (
                                    "Listening...",
                                    palette.primary_container,
                                    palette.on_primary_container,
                                    egui::Stroke::new(1.0, palette.primary),
                                )
                            } else {
                                (
                                    "Record",
                                    palette.surface_container_high,
                                    palette.on_surface,
                                    egui::Stroke::new(1.0, palette.outline_variant),
                                )
                            };
                            if theme::pill_button(
                                ui,
                                egui::RichText::new(rec_label).size(TYPE_LABEL_SM),
                                rec_fill,
                                rec_fg,
                                rec_stroke,
                            )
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
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Clear").size(TYPE_LABEL_SM),
                                palette.surface_container_high,
                                palette.on_surface,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                editor.local_hotkey_text.clear();
                            }
                        });

                        ui.label(
                            egui::RichText::new(
                                "Supports Backspace, Insert, Delete, Numpad0..9 (distinct from 0..9), etc.",
                            )
                            .size(TYPE_LABEL_SM)
                            .color(palette.on_surface_variant),
                        );

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Volume:");
                            theme::m3_capsule_slider(
                                ui,
                                &mut editor.volume,
                                0.0..=1.0,
                                150.0,
                                22.0,
                                palette,
                            );
                        });

                        ui.horizontal(|ui| {
                            theme::m3_switch(ui, &mut editor.looped, palette);
                            ui.label("Loop playback");
                        });
                        ui.horizontal(|ui| {
                            theme::m3_switch(ui, &mut editor.stop_others_on_play, palette);
                            ui.label("Stop other sounds on play");
                        });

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
                        ui.horizontal_wrapped(|ui| {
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

                        ui.horizontal_wrapped(|ui| {
                            ui.label("Pad Color:");
                            let presets: [[u8; 4]; 6] = [
                                [0x00, 0x6A, 0x62, 0xFF],
                                [0x2E, 0x5B, 0x88, 0xFF],
                                [0x6B, 0x4C, 0x9A, 0xFF],
                                [0x9A, 0x4C, 0x2E, 0xFF],
                                [0x8E, 0x6D, 0x10, 0xFF],
                                [0x2B, 0x6E, 0x4A, 0xFF],
                            ];
                            for rgba in presets {
                                let col = egui::Color32::from_rgba_unmultiplied(
                                    rgba[0], rgba[1], rgba[2], rgba[3],
                                );
                                let selected = editor.color == Some(rgba);
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(26.0, 26.0),
                                    egui::Sense::click(),
                                );
                                if ui.is_rect_visible(rect) {
                                    ui.painter().circle_filled(rect.center(), 11.0, col);
                                    if selected {
                                        ui.painter().circle_stroke(
                                            rect.center(),
                                            12.5,
                                            egui::Stroke::new(2.0, palette.primary),
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    editor.color = Some(rgba);
                                }
                            }
                            match &mut editor.color {
                                Some(rgba) => {
                                    ui.color_edit_button_srgba_unmultiplied(rgba);
                                    if theme::pill_button(
                                        ui,
                                        egui::RichText::new("Reset").size(TYPE_LABEL_SM),
                                        palette.surface_container_high,
                                        palette.on_surface,
                                        egui::Stroke::new(1.0, palette.outline_variant),
                                    )
                                    .clicked()
                                    {
                                        editor.color = None;
                                    }
                                }
                                None => {
                                    if theme::pill_button(
                                        ui,
                                        egui::RichText::new("Custom...").size(TYPE_LABEL_SM),
                                        palette.surface_container_high,
                                        palette.on_surface,
                                        egui::Stroke::new(1.0, palette.outline_variant),
                                    )
                                    .clicked()
                                    {
                                        editor.color = Some([0x00, 0x6A, 0x62, 0xFF]);
                                    }
                                }
                            }
                        });

                        if let Some(err) = &editor.error {
                            ui.label(
                                egui::RichText::new(err)
                                    .size(TYPE_BODY_SM)
                                    .color(palette.error),
                            );
                        }

                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Save").strong(),
                                palette.primary,
                                palette.on_primary,
                                egui::Stroke::NONE,
                            )
                            .clicked()
                            {
                                save_requested = true;
                            }
                            if editor.slot_id.is_some()
                                && theme::pill_button(
                                    ui,
                                    "Clear Slot",
                                    palette.error_container,
                                    palette.on_error_container,
                                    egui::Stroke::new(1.0, palette.error),
                                )
                                .clicked()
                            {
                                clear_requested = true;
                            }
                            if theme::pill_button(
                                ui,
                                "Cancel",
                                palette.surface_container,
                                palette.on_surface_variant,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
            });

        if clear_requested {
            let page_idx = editor.page_index;
            let cell_idx = editor.cell_index;
            self.slot_editor = Some(editor);
            self.request_clear_slot(page_idx, cell_idx);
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

    pub(in crate::ui) fn render_page_settings_modal(
        &mut self,
        ui: &mut egui::Ui,
        palette: &M3Palette,
    ) {
        let Some(mut ps) = self.page_settings.take() else {
            return;
        };

        let mut keep_open = true;
        let mut apply_requested = false;
        let mut delete_requested = false;
        let ctx = ui.ctx();
        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let max_h = (avail.height() - 56.0).max(120.0);

        egui::Window::new("Page Settings")
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame(palette))
            .max_width(max_w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .show(ui, |ui| {
                        theme::overline_label(ui, "MODAL · PAGE SETTINGS", palette);
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Name:");
                            ui.text_edit_singleline(&mut ps.name);
                        });
                        ui.horizontal_wrapped(|ui| {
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
                            ui.label(
                                egui::RichText::new(err)
                                    .size(TYPE_BODY_SM)
                                    .color(palette.error),
                            );
                        }

                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if theme::pill_button(
                                ui,
                                egui::RichText::new("Apply").strong(),
                                palette.primary,
                                palette.on_primary,
                                egui::Stroke::NONE,
                            )
                            .clicked()
                            {
                                apply_requested = true;
                            }
                            if theme::pill_button(
                                ui,
                                "Delete Page",
                                palette.error_container,
                                palette.on_error_container,
                                egui::Stroke::new(1.0, palette.error),
                            )
                            .clicked()
                            {
                                delete_requested = true;
                            }
                            if theme::pill_button(
                                ui,
                                "Cancel",
                                palette.surface_container,
                                palette.on_surface_variant,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
            });

        if delete_requested {
            let page_idx = ps.page_index;
            self.page_settings = Some(ps);
            self.request_delete_page(page_idx);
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

    pub(in crate::ui) fn render_missing_files_modal(
        &mut self,
        ctx: &egui::Context,
        palette: &M3Palette,
    ) {
        if !self.missing_files_modal_open {
            return;
        }

        let mut keep_open = true;
        let mut relocate_folder: Option<std::path::PathBuf> = None;
        let mut relink_target: Option<(String, std::path::PathBuf)> = None;
        let missing_snapshot = self.missing_audio_slots.clone();
        let status_snapshot = self.relocation_status.clone();
        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let max_h = (avail.height() - 56.0).max(120.0);

        egui::Window::new("Missing Audio Files")
            .collapsible(false)
            .resizable(true)
            .frame(theme::modal_frame(palette))
            .default_width(520.0_f32.min(max_w))
            .max_width(max_w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .show(ui, |ui| {
                        if missing_snapshot.is_empty() {
                            ui.label("All sound files are resolved.");
                        } else {
                            ui.label(format!(
                                "{} sound file(s) could not be found at their saved paths:",
                                missing_snapshot.len()
                            ));
                        }

                        if let Some(status) = &status_snapshot {
                            ui.label(
                                egui::RichText::new(status)
                                    .size(TYPE_BODY_SM)
                                    .color(palette.primary),
                            );
                        }

                        ui.horizontal_wrapped(|ui| {
                            if theme::pill_button(
                                ui,
                                "Locate Folder...",
                                palette.primary,
                                palette.on_primary,
                                egui::Stroke::NONE,
                            )
                            .clicked()
                                && let Some(folder) = Self::pick_folder()
                            {
                                relocate_folder = Some(folder);
                            }
                            if theme::pill_button(
                                ui,
                                "Close",
                                palette.surface_container,
                                palette.on_surface_variant,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                keep_open = false;
                            }
                        });

                        if !missing_snapshot.is_empty() {
                            ui.add_space(6.0);
                            for item in &missing_snapshot {
                                egui::Frame::new()
                                    .fill(palette.surface_container)
                                    .stroke(egui::Stroke::new(1.0, palette.outline_variant))
                                    .corner_radius(egui::CornerRadius::same(SHAPE_MD))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.vertical(|ui| {
                                                ui.strong(format!(
                                                    "{} / {}",
                                                    item.page_name, item.slot_label
                                                ));
                                                ui.label(
                                                    egui::RichText::new(
                                                        item.original_path
                                                            .to_string_lossy()
                                                            .as_ref(),
                                                    )
                                                    .size(TYPE_LABEL_SM)
                                                    .color(palette.on_surface_variant),
                                                );
                                            });
                                            if ui.button("Relink...").clicked()
                                                && let Some(new_path) = Self::pick_audio_file()
                                            {
                                                relink_target =
                                                    Some((item.slot_id.clone(), new_path));
                                            }
                                        });
                                    });
                            }
                        }
                    });
            });

        if let Some(folder) = relocate_folder {
            let _ = self.relocate_missing_in_folder(&folder);
        }
        if let Some((slot_id, new_path)) = relink_target {
            let _ = self.relink_slot_audio(&slot_id, new_path);
        }
        if !keep_open {
            self.missing_files_modal_open = false;
        }
    }

    pub(in crate::ui) fn render_confirmation_modal(
        &mut self,
        ctx: &egui::Context,
        palette: &M3Palette,
    ) {
        let Some(mut pending) = self.pending_confirmation.take() else {
            return;
        };

        if self.capturing_hotkey.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }

        let title = match &pending {
            PendingConfirmation::DeletePage { .. } => "Confirm Delete Page",
            PendingConfirmation::ClearSlot { .. } => "Confirm Clear Slot",
            PendingConfirmation::ImportConfig { .. } => "Confirm Import Configuration",
        };

        let mut confirm_clicked = false;
        let mut cancel_clicked = false;
        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let max_h = (avail.height() - 56.0).max(120.0);

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame(palette))
            .max_width(max_w)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(max_h)
                    .show(ui, |ui| {
                        match &mut pending {
                            PendingConfirmation::DeletePage {
                                page_name,
                                slot_count,
                                ..
                            } => {
                                ui.label(format!(
                                    "Delete page '{page_name}' and its {slot_count} slot(s)? This cannot be undone."
                                ));
                            }
                            PendingConfirmation::ClearSlot { slot_label, .. } => {
                                ui.label(format!(
                                    "Clear slot '{slot_label}'? Its audio assignment and hotkeys will be removed."
                                ));
                            }
                            PendingConfirmation::ImportConfig {
                                path,
                                keep_current_audio,
                                page_count,
                                slot_count,
                                missing_count,
                                ..
                            } => {
                                ui.label(format!(
                                    "Import configuration from '{}'?",
                                    path.display()
                                ));
                                ui.label(format!(
                                    "This will replace your current pages with {page_count} page(s) and {slot_count} slot(s)."
                                ));
                                if *missing_count > 0 {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{missing_count} audio file(s) in this config were not found on this machine."
                                        ))
                                        .size(TYPE_BODY_SM)
                                        .color(palette.warning),
                                    );
                                }
                                ui.checkbox(
                                    keep_current_audio,
                                    "Keep my current audio device & passthrough settings",
                                );
                            }
                        }

                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            let (confirm_label, is_destructive) = match &pending {
                                PendingConfirmation::DeletePage { .. } => ("Delete Page", true),
                                PendingConfirmation::ClearSlot { .. } => ("Clear Slot", true),
                                PendingConfirmation::ImportConfig { .. } => {
                                    ("Import & Replace", false)
                                }
                            };
                            let (fill, fg, stroke) = if is_destructive {
                                (
                                    palette.error_container,
                                    palette.on_error_container,
                                    egui::Stroke::new(1.0, palette.error),
                                )
                            } else {
                                (palette.primary, palette.on_primary, egui::Stroke::NONE)
                            };
                            if theme::pill_button(
                                ui,
                                egui::RichText::new(confirm_label).strong(),
                                fill,
                                fg,
                                stroke,
                            )
                            .clicked()
                            {
                                confirm_clicked = true;
                            }
                            if theme::pill_button(
                                ui,
                                "Cancel",
                                palette.surface_container,
                                palette.on_surface_variant,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                            {
                                cancel_clicked = true;
                            }
                        });
                    });
            });

        if cancel_clicked {
            return;
        }
        self.pending_confirmation = Some(pending);
        if confirm_clicked {
            self.confirm_pending_action();
        }
    }
}
