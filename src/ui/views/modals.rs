use eframe::egui;

use crate::model::{MAX_PAGE_GRID_DIM, MIN_PAGE_GRID_DIM};
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, TYPE_BODY_SM, TYPE_HEADLINE_SM, TYPE_LABEL_LG, TYPE_LABEL_SM,
    TYPE_TITLE_MD,
};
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
        let modal_w = 480.0_f32.min(max_w);
        let scroll_max_h = (avail.height() - 84.0).max(96.0);

        let default_pos = egui::pos2(
            (avail.center().x - 240.0).max(avail.left() + 12.0),
            avail.top() + 8.0,
        );

        egui::Window::new("Edit Sound Slot")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_pos(default_pos)
            .frame(theme::modal_frame(palette))
            .default_width(modal_w)
            .min_width(modal_w)
            .default_height((avail.height() - 16.0).max(160.0))
            .max_width(modal_w)
            .show(ctx, |ui| {
                let scroll = &mut ui.style_mut().spacing.scroll;
                scroll.floating = false;
                scroll.bar_width = 8.0;
                scroll.bar_inner_margin = 14.0;
                scroll.bar_outer_margin = 2.0;

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Edit Sound Slot")
                            .size(TYPE_HEADLINE_SM)
                            .strong()
                            .color(palette.on_surface),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_pill_button(
                            ui,
                            Icon::X,
                            20.0,
                            egui::vec2(40.0, 40.0),
                            palette.surface_container,
                            palette.on_surface_variant,
                            egui::Stroke::new(1.0, palette.outline_variant),
                        )
                        .on_hover_text("Close")
                        .clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
                ui.separator();
                ui.add_space(2.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height(scroll_max_h)
                    .show(ui, |ui| {
                        let content_w = ui.available_width().min(modal_w - 44.0);
                        let inner_card_w = (content_w - 26.0).max(160.0);
                        let label_w = if inner_card_w >= 320.0 { 134.0 } else { 86.0 };
                        let ctrl_w = (inner_card_w - label_w - 10.0).max(110.0);

                        // Card 1: Identity & Audio Source
                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);

                            ui.label(
                                egui::RichText::new("Identity & Audio Source")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(2.0);

                            egui::Grid::new("slot_editor_identity_grid")
                                .num_columns(2)
                                .spacing([10.0, 4.0])
                                .min_col_width(label_w)
                                .show(ui, |ui| {
                                    ui.label("Label");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut editor.label)
                                            .desired_width((ctrl_w - 10.0).max(100.0)),
                                    );
                                    ui.end_row();

                                    ui.label("Audio File");
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut editor.audio_path_text)
                                                .desired_width((ctrl_w - 190.0).max(70.0)),
                                        );
                                        if theme::pill_button(
                                            ui,
                                            egui::RichText::new("Browse...").size(TYPE_LABEL_LG),
                                            palette.surface_container_high,
                                            palette.on_surface,
                                            egui::Stroke::new(1.0, palette.outline_variant),
                                        )
                                        .clicked()
                                            && let Some(path) = Self::pick_audio_file()
                                        {
                                            editor.audio_path_text =
                                                path.to_string_lossy().into_owned();
                                        }
                                        if theme::pill_button(
                                            ui,
                                            egui::RichText::new("Clear").size(TYPE_LABEL_LG),
                                            palette.surface_container_high,
                                            palette.on_surface,
                                            egui::Stroke::new(1.0, palette.outline_variant),
                                        )
                                        .clicked()
                                        {
                                            editor.audio_path_text.clear();
                                        }
                                    });
                                    ui.end_row();
                                });
                        });

                        ui.add_space(4.0);

                        // Card 2: Hotkeys
                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);
                            let recorder_w = (ctrl_w - 78.0).max(110.0);

                            ui.label(
                                egui::RichText::new("Hotkeys")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(2.0);

                            egui::Grid::new("slot_editor_hotkeys_grid")
                                .num_columns(2)
                                .spacing([10.0, 4.0])
                                .min_col_width(label_w)
                                .show(ui, |ui| {
                                    ui.label("Global Hotkey");
                                    ui.horizontal(|ui| {
                                        let listening = self.capturing_hotkey
                                            == Some(HotkeyCaptureTarget::SlotGlobal);
                                        if theme::hotkey_recorder(
                                            ui,
                                            egui::Id::unique("slot_global_hotkey_recorder"),
                                            &editor.hotkey_text,
                                            listening,
                                            recorder_w,
                                            palette,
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
                                            egui::RichText::new("Clear").size(TYPE_LABEL_LG),
                                            palette.surface_container_high,
                                            palette.on_surface,
                                            egui::Stroke::new(1.0, palette.outline_variant),
                                        )
                                        .clicked()
                                        {
                                            editor.hotkey_text.clear();
                                            if self.capturing_hotkey
                                                == Some(HotkeyCaptureTarget::SlotGlobal)
                                            {
                                                self.capturing_hotkey = None;
                                            }
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("Local Hotkey");
                                    ui.horizontal(|ui| {
                                        let listening = self.capturing_hotkey
                                            == Some(HotkeyCaptureTarget::SlotLocal);
                                        if theme::hotkey_recorder(
                                            ui,
                                            egui::Id::unique("slot_local_hotkey_recorder"),
                                            &editor.local_hotkey_text,
                                            listening,
                                            recorder_w,
                                            palette,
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
                                            egui::RichText::new("Clear").size(TYPE_LABEL_LG),
                                            palette.surface_container_high,
                                            palette.on_surface,
                                            egui::Stroke::new(1.0, palette.outline_variant),
                                        )
                                        .clicked()
                                        {
                                            editor.local_hotkey_text.clear();
                                            if self.capturing_hotkey
                                                == Some(HotkeyCaptureTarget::SlotLocal)
                                            {
                                                self.capturing_hotkey = None;
                                            }
                                        }
                                    });
                                    ui.end_row();
                                });

                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(
                                        "Click a hotkey field to record. Supports Backspace, Insert, Delete, Numpad0..9 (distinct from 0..9), etc.",
                                    )
                                    .size(TYPE_LABEL_SM)
                                    .color(palette.on_surface_variant),
                                )
                                .wrap(),
                            );
                        });

                        ui.add_space(4.0);

                        // Card 3: Playback & Chaining
                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);

                            ui.label(
                                egui::RichText::new("Playback & Chaining")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(2.0);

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

                            egui::Grid::new("slot_editor_playback_grid")
                                .num_columns(2)
                                .spacing([10.0, 4.0])
                                .min_col_width(label_w)
                                .show(ui, |ui| {
                                    ui.label("Volume");
                                    theme::m3_capsule_slider(
                                        ui,
                                        &mut editor.volume,
                                        0.0..=1.0,
                                        150.0_f32.min(ctrl_w),
                                        22.0,
                                        palette,
                                    );
                                    ui.end_row();

                                    ui.label("Loop playback");
                                    theme::m3_switch(ui, &mut editor.looped, palette);
                                    ui.end_row();

                                    ui.label("Stop others on play");
                                    theme::m3_switch(ui, &mut editor.stop_others_on_play, palette);
                                    ui.end_row();

                                    ui.label("Trigger another sound");
                                    egui::ComboBox::from_id_salt("trigger_slot_combo")
                                        .width(ctrl_w.min(240.0))
                                        .selected_text(selected_trigger_text)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut editor.trigger_slot_id,
                                                None,
                                                "None",
                                            );
                                            for (id, label) in &trigger_candidates {
                                                ui.selectable_value(
                                                    &mut editor.trigger_slot_id,
                                                    Some(id.clone()),
                                                    label,
                                                );
                                            }
                                        });
                                    ui.end_row();
                                });
                        });

                        ui.add_space(4.0);

                        // Card 4: Pad Color
                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);
                            ui.label(
                                egui::RichText::new("Pad Color")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(2.0);

                            ui.horizontal_wrapped(|ui| {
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
                                            egui::RichText::new("Reset").size(TYPE_LABEL_LG),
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
                                            egui::RichText::new("Custom...").size(TYPE_LABEL_LG),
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
                        });

                        if let Some(err) = &editor.error {
                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(palette.error_container)
                                .stroke(egui::Stroke::new(1.0, palette.error))
                                .corner_radius(egui::CornerRadius::same(SHAPE_MD))
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_width((content_w - 22.0).max(120.0));
                                    ui.label(
                                        egui::RichText::new(err)
                                            .size(TYPE_BODY_SM)
                                            .color(palette.on_error_container),
                                    );
                                });
                        }

                        ui.add_space(2.0);
                        ui.separator();
                        if ui.available_width() >= 340.0 {
                            ui.horizontal(|ui| {
                                if editor.slot_id.is_some()
                                    && theme::pill_button_sized(
                                        ui,
                                        egui::RichText::new("Clear Slot").size(14.5).strong(),
                                        egui::vec2(108.0, 38.0),
                                        palette.error_container,
                                        palette.on_error_container,
                                        egui::Stroke::new(1.0, palette.error),
                                    )
                                    .clicked()
                                {
                                    clear_requested = true;
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if theme::pill_button_sized(
                                            ui,
                                            egui::RichText::new("Cancel").size(14.5).strong(),
                                            egui::vec2(96.0, 38.0),
                                            palette.surface_container,
                                            palette.on_surface_variant,
                                            egui::Stroke::new(1.0, palette.outline_variant),
                                        )
                                        .clicked()
                                        {
                                            keep_open = false;
                                        }
                                        if theme::pill_button_sized(
                                            ui,
                                            egui::RichText::new("Save").size(14.5).strong(),
                                            egui::vec2(96.0, 38.0),
                                            palette.primary,
                                            palette.on_primary,
                                            egui::Stroke::NONE,
                                        )
                                        .clicked()
                                        {
                                            save_requested = true;
                                        }
                                    },
                                );
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                if theme::pill_button_sized(
                                    ui,
                                    egui::RichText::new("Save").size(14.5).strong(),
                                    egui::vec2(96.0, 38.0),
                                    palette.primary,
                                    palette.on_primary,
                                    egui::Stroke::NONE,
                                )
                                .clicked()
                                {
                                    save_requested = true;
                                }
                                if editor.slot_id.is_some()
                                    && theme::pill_button_sized(
                                        ui,
                                        egui::RichText::new("Clear Slot").size(14.5).strong(),
                                        egui::vec2(108.0, 38.0),
                                        palette.error_container,
                                        palette.on_error_container,
                                        egui::Stroke::new(1.0, palette.error),
                                    )
                                    .clicked()
                                {
                                    clear_requested = true;
                                }
                                if theme::pill_button_sized(
                                    ui,
                                    egui::RichText::new("Cancel").size(14.5).strong(),
                                    egui::vec2(96.0, 38.0),
                                    palette.surface_container,
                                    palette.on_surface_variant,
                                    egui::Stroke::new(1.0, palette.outline_variant),
                                )
                                .clicked()
                                {
                                    keep_open = false;
                                }
                            });
                        }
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
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Apply").size(14.5).strong(),
                                egui::vec2(96.0, 38.0),
                                palette.primary,
                                palette.on_primary,
                                egui::Stroke::NONE,
                            )
                            .clicked()
                            {
                                apply_requested = true;
                            }
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Delete Page").size(14.5).strong(),
                                egui::vec2(108.0, 38.0),
                                palette.error_container,
                                palette.on_error_container,
                                egui::Stroke::new(1.0, palette.error),
                            )
                            .clicked()
                            {
                                delete_requested = true;
                            }
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Cancel").size(14.5).strong(),
                                egui::vec2(96.0, 38.0),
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

        let modal_w = 520.0_f32.min(max_w);

        egui::Window::new("Missing Audio Files")
            .collapsible(false)
            .resizable(false)
            .frame(theme::modal_frame(palette))
            .min_width(modal_w)
            .max_width(modal_w)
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
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Locate Folder...").size(14.5).strong(),
                                egui::vec2(0.0, 38.0),
                                palette.primary,
                                palette.on_primary,
                                egui::Stroke::NONE,
                            )
                            .clicked()
                                && let Some(folder) = Self::pick_folder()
                            {
                                relocate_folder = Some(folder);
                            }
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Close").size(14.5).strong(),
                                egui::vec2(112.0, 38.0),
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
                                            if theme::pill_button(
                                                ui,
                                                egui::RichText::new("Relink...")
                                                    .size(TYPE_LABEL_LG),
                                                palette.surface_container_high,
                                                palette.on_surface,
                                                egui::Stroke::new(1.0, palette.outline_variant),
                                            )
                                            .clicked()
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
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new(confirm_label).size(14.5).strong(),
                                egui::vec2(96.0, 38.0),
                                fill,
                                fg,
                                stroke,
                            )
                            .clicked()
                            {
                                confirm_clicked = true;
                            }
                            if theme::pill_button_sized(
                                ui,
                                egui::RichText::new("Cancel").size(14.5).strong(),
                                egui::vec2(96.0, 38.0),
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

    pub(in crate::ui) fn render_update_available_modal(
        &mut self,
        ctx: &egui::Context,
        palette: &M3Palette,
    ) {
        let Some(info) = self.available_update.clone() else {
            return;
        };

        let higher_modal_open = self.slot_editor.is_some()
            || self.page_settings.is_some()
            || self.pending_confirmation.is_some()
            || self.missing_files_modal_open;
        if !higher_modal_open
            && self.capturing_hotkey.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.dismiss_available_update();
            return;
        }

        let mut open_clicked = false;
        let mut skip_clicked = false;
        let mut later_clicked = false;

        let avail = ctx.content_rect();
        let max_w = (avail.width() - 24.0).max(260.0);
        let modal_w = 440.0_f32.min(max_w);
        let scroll_max_h = (avail.height() - 150.0).max(86.0);
        let default_pos = egui::pos2(
            (avail.center().x - modal_w * 0.5).max(avail.left() + 12.0),
            (avail.top() + 36.0)
                .min(avail.bottom() - 120.0)
                .max(avail.top() + 8.0),
        );

        egui::Window::new("Update Available")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_pos(default_pos)
            .frame(theme::modal_frame(palette))
            .default_width(modal_w)
            .min_width(modal_w)
            .max_width(modal_w)
            .show(ctx, |ui| {
                let scroll = &mut ui.style_mut().spacing.scroll;
                scroll.floating = false;
                scroll.bar_width = 8.0;
                scroll.bar_inner_margin = 14.0;
                scroll.bar_outer_margin = 2.0;

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Update Available")
                            .size(TYPE_HEADLINE_SM)
                            .strong()
                            .color(palette.on_surface),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_pill_button(
                            ui,
                            Icon::X,
                            20.0,
                            egui::vec2(40.0, 40.0),
                            palette.surface_container,
                            palette.on_surface_variant,
                            egui::Stroke::new(1.0, palette.outline_variant),
                        )
                        .on_hover_text("Close")
                        .clicked()
                        {
                            later_clicked = true;
                        }
                    });
                });
                ui.separator();
                ui.add_space(2.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height(scroll_max_h)
                    .show(ui, |ui| {
                        let content_w = ui.available_width().min(modal_w - 44.0);
                        let inner_card_w = (content_w - 26.0).max(160.0);

                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Current: v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .size(TYPE_BODY_SM)
                                    .color(palette.on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new("->")
                                        .size(TYPE_BODY_SM)
                                        .color(palette.on_surface_variant),
                                );
                                ui.label(
                                    egui::RichText::new(format!("Latest: {}", info.tag_name))
                                        .size(TYPE_TITLE_MD)
                                        .strong()
                                        .color(palette.primary),
                                );
                            });

                            if let Some(notes) = &info.release_notes {
                                ui.add_space(6.0);
                                theme::overline_label(ui, "RELEASE NOTES", palette);
                                ui.add_space(2.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(notes)
                                            .size(TYPE_BODY_SM)
                                            .color(palette.on_surface_variant),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if theme::pill_button_sized(
                        ui,
                        egui::RichText::new("Open Release").size(14.5).strong(),
                        egui::vec2(0.0, 38.0),
                        palette.primary,
                        palette.on_primary,
                        egui::Stroke::NONE,
                    )
                    .clicked()
                    {
                        open_clicked = true;
                    }
                    if theme::pill_button_sized(
                        ui,
                        egui::RichText::new("Skip This Version").size(14.5).strong(),
                        egui::vec2(0.0, 38.0),
                        palette.surface_container,
                        palette.on_surface_variant,
                        egui::Stroke::new(1.0, palette.outline_variant),
                    )
                    .clicked()
                    {
                        skip_clicked = true;
                    }
                    if theme::pill_button_sized(
                        ui,
                        egui::RichText::new("Later").size(14.5).strong(),
                        egui::vec2(0.0, 38.0),
                        palette.surface_container,
                        palette.on_surface_variant,
                        egui::Stroke::new(1.0, palette.outline_variant),
                    )
                    .clicked()
                    {
                        later_clicked = true;
                    }
                });
            });

        if open_clicked {
            self.open_available_update();
        } else if skip_clicked {
            self.skip_available_update();
        } else if later_clicked {
            self.dismiss_available_update();
        }
    }
}
