use eframe::egui;

use crate::model::ThemeMode;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, SHAPE_PILL, SHAPE_SM, TYPE_BODY_SM, TYPE_LABEL_LG, TYPE_LABEL_SM,
};
use crate::ui::{HotkeyCaptureTarget, SoundboardApp};

impl SoundboardApp {
    pub(in crate::ui) fn render_top_bar(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let panel_frame = egui::Frame::side_top_panel(ui.style())
            .fill(palette.surface)
            .inner_margin(egui::Margin::ZERO)
            .stroke(egui::Stroke::NONE);

        egui::Panel::top("top_bar")
            .frame(panel_frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                let card_frame = egui::Frame::new()
                    .fill(palette.surface_container)
                    .stroke(egui::Stroke::new(1.0, palette.outline_variant))
                    .corner_radius(egui::CornerRadius::same(18))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .outer_margin(egui::Margin {
                        left: 16,
                        top: 14,
                        right: 16,
                        bottom: 6,
                    });

                card_frame.show(ui, |ui| {
                    let wide = ui.available_width() >= 860.0;
                    if wide {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            self.render_top_bar_left(ui, palette);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    self.render_top_bar_right_rtl(ui, palette);
                                },
                            );
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                            self.render_top_bar_left(ui, palette);
                            self.render_top_bar_right_ltr(ui, palette);
                        });
                    }
                });

                self.render_status_banners(ui, palette);
            });
    }

    fn render_top_bar_left(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let any_playing = !self.playing_slots.is_empty();
        let silence_stroke = if any_playing {
            egui::Stroke::new(1.0, palette.error)
        } else {
            egui::Stroke::NONE
        };
        if icons::icon_text_pill_button(
            ui,
            Some(Icon::VolumeX),
            "Silence",
            None,
            TYPE_LABEL_LG,
            true,
            palette.error_container,
            palette.on_error_container,
            silence_stroke,
        )
        .on_hover_text("Silence (Stop All)")
        .clicked()
        {
            self.silence_all();
        }

        let mut selected_device = self.config.audio.output_device.clone();
        let selected_label = selected_device
            .as_deref()
            .or(self.active_output_device.as_deref())
            .unwrap_or("System Default");
        let out_btn = icons::icon_text_pill_button(
            ui,
            None,
            &format!("Out: {selected_label}"),
            Some(Icon::ChevronDown),
            TYPE_LABEL_SM,
            false,
            palette.surface_container_high,
            palette.on_surface,
            egui::Stroke::new(1.0, palette.outline_variant),
        );
        let mut refresh_clicked = false;
        egui::Popup::from_toggle_button_response(&out_btn)
            .id(egui::Id::unique("output_device_popover"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(210.0);
                if ui
                    .selectable_label(selected_device.is_none(), "System Default")
                    .clicked()
                {
                    selected_device = None;
                    ui.close();
                }
                for device in &self.available_devices {
                    let is_sel = selected_device.as_deref() == Some(device.as_str());
                    if ui.selectable_label(is_sel, device.as_str()).clicked() {
                        selected_device = Some(device.clone());
                        ui.close();
                    }
                }
                ui.separator();
                if icons::icon_text_pill_button(
                    ui,
                    Some(Icon::RefreshCw),
                    "Refresh Devices",
                    None,
                    TYPE_LABEL_SM,
                    false,
                    palette.surface_container_high,
                    palette.on_surface,
                    egui::Stroke::new(1.0, palette.outline_variant),
                )
                .clicked()
                {
                    refresh_clicked = true;
                    ui.close();
                }
            });
        if selected_device != self.config.audio.output_device {
            self.select_output_device(selected_device);
        }
        if refresh_clicked {
            self.refresh_devices();
        }

        let extra_count = self.config.audio.extra_output_devices.len();
        let routing_label = if extra_count > 0 {
            format!("Routing (+{extra_count})")
        } else {
            "Routing".to_string()
        };
        let routing_stroke = if self.routing_window_open {
            egui::Stroke::new(1.0, palette.primary)
        } else {
            egui::Stroke::NONE
        };
        if icons::icon_text_pill_button(
            ui,
            Some(Icon::SlidersHorizontal),
            &routing_label,
            None,
            TYPE_LABEL_SM,
            false,
            palette.secondary_container,
            palette.on_secondary_container,
            routing_stroke,
        )
        .clicked()
        {
            self.routing_window_open = !self.routing_window_open;
        }

        if self.config.audio.passthrough.enabled {
            let muted = self.config.audio.passthrough.muted;
            let (mic_icon, mic_label, mic_fill, mic_fg, mic_stroke) = if muted {
                (
                    Icon::MicOff,
                    "Mic: Muted",
                    palette.error_container,
                    palette.on_error_container,
                    egui::Stroke::new(1.0, palette.error),
                )
            } else {
                (
                    Icon::Mic,
                    "Mic: Live",
                    palette.positive_container,
                    palette.on_positive_container,
                    egui::Stroke::NONE,
                )
            };
            if icons::icon_text_pill_button(
                ui,
                Some(mic_icon),
                mic_label,
                None,
                TYPE_LABEL_SM,
                false,
                mic_fill,
                mic_fg,
                mic_stroke,
            )
            .clicked()
            {
                self.set_passthrough_muted(!muted);
            }
        }
    }

    fn render_top_bar_right_rtl(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        self.render_theme_pill(ui, palette);
        self.render_config_pill(ui, palette);
        self.render_search_pill(ui, palette);
        self.render_volume_capsule(ui, palette);
    }

    fn render_top_bar_right_ltr(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        self.render_volume_capsule(ui, palette);
        self.render_search_pill(ui, palette);
        self.render_config_pill(ui, palette);
        self.render_theme_pill(ui, palette);
    }

    fn render_volume_capsule(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let mut vol = self.config.audio.master_volume;
        let resp = theme::m3_capsule_slider(ui, &mut vol, 0.0..=1.0, 108.0, 22.0, palette)
            .on_hover_text("Master Volume");
        if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
            self.set_master_volume(vol, true);
        } else if resp.changed() {
            self.set_master_volume(vol, false);
        }
    }

    fn render_search_pill(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let search_id = egui::Id::unique("quick_search_input");
        let pill_frame = egui::Frame::new()
            .fill(palette.surface_container_high)
            .stroke(egui::Stroke::new(1.0, palette.outline_variant))
            .corner_radius(egui::CornerRadius::same(SHAPE_PILL))
            .inner_margin(egui::Margin::symmetric(10, 4));

        pill_frame.show(ui, |ui| {
            ui.set_min_height(20.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(13.0, 13.0), egui::Sense::hover());
                icons::paint_icon(
                    ui.painter(),
                    icon_rect,
                    Icon::Search,
                    palette.on_surface_variant,
                );
                let width = if self.search_query.is_empty() {
                    114.0
                } else {
                    92.0
                };
                let search_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .id(search_id)
                        .frame(egui::Frame::NONE)
                        .desired_width(width)
                        .hint_text("Search (Ctrl+F)"),
                );
                if search_resp.changed() {
                    self.selected_search_index = 0;
                }
                if self.focus_search_requested {
                    search_resp.request_focus();
                    self.focus_search_requested = false;
                }
                if !self.search_query.is_empty()
                    && icons::icon_pill_button(
                        ui,
                        Icon::X,
                        11.0,
                        egui::vec2(18.0, 18.0),
                        egui::Color32::TRANSPARENT,
                        palette.on_surface_variant,
                        egui::Stroke::NONE,
                    )
                    .clicked()
                {
                    self.clear_search();
                }
            });
        });
    }

    fn render_config_pill(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let popup_id = egui::Id::unique("config_popover");
        let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
        let (fill, fg, stroke) = if is_open {
            (
                palette.primary_container,
                palette.on_primary_container,
                egui::Stroke::new(1.0, palette.primary),
            )
        } else {
            (
                palette.surface_container_high,
                palette.on_surface,
                egui::Stroke::new(1.0, palette.outline_variant),
            )
        };
        let config_btn = icons::icon_text_pill_button(
            ui,
            None,
            "Config",
            Some(Icon::ChevronDown),
            TYPE_LABEL_LG,
            false,
            fill,
            fg,
            stroke,
        );
        egui::Popup::from_toggle_button_response(&config_btn)
            .id(popup_id)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(296.0);
                self.render_config_popover(ui, palette);
            });
    }

    fn render_theme_pill(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let (theme_icon, theme_label) = match self.config.theme {
            ThemeMode::System => (Icon::Monitor, "System"),
            ThemeMode::Dark => (Icon::Moon, "Dark"),
            ThemeMode::Light => (Icon::Sun, "Light"),
        };
        let theme_btn = icons::icon_text_pill_button(
            ui,
            Some(theme_icon),
            theme_label,
            Some(Icon::ChevronDown),
            TYPE_LABEL_SM,
            true,
            palette.primary_container,
            palette.on_primary_container,
            egui::Stroke::NONE,
        );
        egui::Popup::from_toggle_button_response(&theme_btn)
            .id(egui::Id::unique("theme_mode_popover"))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                for (mode, label) in [
                    (ThemeMode::System, "System"),
                    (ThemeMode::Dark, "Dark"),
                    (ThemeMode::Light, "Light"),
                ] {
                    if ui
                        .selectable_label(self.config.theme == mode, label)
                        .clicked()
                    {
                        self.set_theme_mode(mode);
                        ui.close();
                    }
                }
            });
    }

    fn render_config_popover(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        theme::overline_label(ui, "SILENCE HOTKEYS & BACKUP", palette);
        ui.add_space(6.0);

        ui.label(
            egui::RichText::new("Global Silence Hotkey")
                .size(TYPE_LABEL_SM)
                .color(palette.on_surface_variant),
        );
        ui.horizontal(|ui| {
            let global_resp = ui.add(
                egui::TextEdit::singleline(&mut self.silence_hotkey_text)
                    .id(egui::Id::unique("global_silence_hotkey_input"))
                    .desired_width(110.0)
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
        });

        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Local Silence Hotkey")
                .size(TYPE_LABEL_SM)
                .color(palette.on_surface_variant),
        );
        ui.horizontal(|ui| {
            let local_resp = ui.add(
                egui::TextEdit::singleline(&mut self.silence_local_hotkey_text)
                    .id(egui::Id::unique("local_silence_hotkey_input"))
                    .desired_width(110.0)
                    .hint_text("e.g. Escape"),
            );
            let local_listening = self.capturing_hotkey == Some(HotkeyCaptureTarget::LocalSilence);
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
            if self.config.silence_local_hotkey.is_some() && ui.small_button("Clear").clicked() {
                let _ = self.set_silence_local_hotkey(None);
            }
        });

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Theme")
                .size(TYPE_LABEL_SM)
                .color(palette.on_surface_variant),
        );
        ui.horizontal(|ui| {
            for (mode, label) in [
                (ThemeMode::System, "System"),
                (ThemeMode::Dark, "Dark"),
                (ThemeMode::Light, "Light"),
            ] {
                let selected = self.config.theme == mode;
                let (fill, fg, stroke) = if selected {
                    (
                        palette.primary_container,
                        palette.on_primary_container,
                        egui::Stroke::new(1.0, palette.primary),
                    )
                } else {
                    (
                        palette.surface_container,
                        palette.on_surface_variant,
                        egui::Stroke::new(1.0, palette.outline_variant),
                    )
                };
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new(label).size(TYPE_LABEL_SM).color(fg))
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(egui::CornerRadius::same(SHAPE_SM)),
                    )
                    .clicked()
                {
                    self.set_theme_mode(mode);
                }
            }
        });

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Configuration Backup")
                .size(TYPE_LABEL_SM)
                .color(palette.on_surface_variant),
        );
        ui.horizontal(|ui| {
            if theme::pill_button(
                ui,
                egui::RichText::new("Export JSON...").size(TYPE_LABEL_SM),
                palette.surface_container_high,
                palette.on_surface,
                egui::Stroke::new(1.0, palette.outline_variant),
            )
            .clicked()
                && let Some(path) = Self::pick_json_export_file()
            {
                let _ = self.export_config_to_path(&path);
            }
            if theme::pill_button(
                ui,
                egui::RichText::new("Import JSON...").size(TYPE_LABEL_SM),
                palette.surface_container_high,
                palette.on_surface,
                egui::Stroke::new(1.0, palette.outline_variant),
            )
            .clicked()
                && let Some(path) = Self::pick_json_import_file()
            {
                let _ = self.request_import_config(path);
            }
        });
    }

    fn render_status_banners(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        if !self.missing_audio_slots.is_empty() && !self.missing_banner_dismissed {
            let missing_count = self.missing_audio_slots.len();
            banner_frame(
                palette.warning_container,
                egui::Stroke::new(1.0, palette.warning),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{missing_count} sound file(s) could not be found on disk."
                        ))
                        .size(TYPE_BODY_SM)
                        .color(palette.on_warning_container),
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
            });
        }

        if let Some(status) = self.relocation_status.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.primary_container,
                egui::Stroke::new(1.0, palette.primary),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(status)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_primary_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.relocation_status = None;
            }
        }

        if let Some(warning) = self.config_warning.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.warning_container,
                egui::Stroke::new(1.0, palette.warning),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(warning)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_warning_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.config_warning = None;
            }
        }

        if !self.hotkey_warnings.is_empty() {
            let warnings = self.hotkey_warnings.join(" | ");
            let mut dismiss = false;
            banner_frame(
                palette.warning_container,
                egui::Stroke::new(1.0, palette.warning),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(warnings)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_warning_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.hotkey_warnings.clear();
            }
        }

        if let Some(warning) = self.audio_warning.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.warning_container,
                egui::Stroke::new(1.0, palette.warning),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(warning)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_warning_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.audio_warning = None;
            }
        }

        if let Some(warning) = self.passthrough_warning.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.warning_container,
                egui::Stroke::new(1.0, palette.warning),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(warning)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_warning_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.passthrough_warning = None;
            }
        }

        if let Some(err) = self.passthrough_error.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.error_container,
                egui::Stroke::new(1.0, palette.error),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(err)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_error_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.passthrough_error = None;
            }
        }

        if let Some(err) = self.audio_error.clone() {
            let mut dismiss = false;
            banner_frame(
                palette.error_container,
                egui::Stroke::new(1.0, palette.error),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(err)
                            .size(TYPE_BODY_SM)
                            .color(palette.on_error_container),
                    );
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = true;
                    }
                });
            });
            if dismiss {
                self.audio_error = None;
            }
        }
    }

    pub(in crate::ui) fn render_quick_search_results(
        &mut self,
        ui: &mut egui::Ui,
        palette: &M3Palette,
    ) {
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

        let search_frame = egui::Frame::side_top_panel(ui.style())
            .fill(palette.surface)
            .inner_margin(egui::Margin::symmetric(16, 4))
            .stroke(egui::Stroke::NONE);

        egui::Panel::top("quick_search_results")
            .frame(search_frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                if matches.is_empty() {
                    ui.label(
                        egui::RichText::new("No matching sounds.")
                            .size(TYPE_BODY_SM)
                            .color(palette.on_surface_variant),
                    );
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
                        let selected = idx == selected_idx;
                        let (fill, fg, stroke) = if selected {
                            (
                                palette.primary_container,
                                palette.on_primary_container,
                                egui::Stroke::new(1.0, palette.primary),
                            )
                        } else {
                            (
                                palette.surface_container_high,
                                palette.on_surface,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                        };
                        if theme::pill_button(
                            ui,
                            egui::RichText::new(text).size(TYPE_LABEL_SM),
                            fill,
                            fg,
                            stroke,
                        )
                        .clicked()
                        {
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

    pub(in crate::ui) fn render_page_tabs(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let tabs_frame = egui::Frame::side_top_panel(ui.style())
            .fill(palette.surface)
            .inner_margin(egui::Margin::symmetric(16, 6))
            .stroke(egui::Stroke::NONE);

        egui::Panel::top("page_tabs")
            .frame(tabs_frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                let wide = ui.available_width() >= 520.0;
                if wide {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        self.render_page_tab_buttons(ui, palette);
                        if !self.config.pages.is_empty() {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::pill_button(
                                        ui,
                                        egui::RichText::new("Page Settings").size(TYPE_LABEL_SM),
                                        palette.surface_container,
                                        palette.on_surface_variant,
                                        egui::Stroke::new(1.0, palette.outline_variant),
                                    )
                                    .clicked()
                                    {
                                        self.open_page_settings(self.active_page_index);
                                    }
                                },
                            );
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                        self.render_page_tab_buttons(ui, palette);
                        if !self.config.pages.is_empty()
                            && theme::pill_button(
                                ui,
                                egui::RichText::new("Page Settings").size(TYPE_LABEL_SM),
                                palette.surface_container,
                                palette.on_surface_variant,
                                egui::Stroke::new(1.0, palette.outline_variant),
                            )
                            .clicked()
                        {
                            self.open_page_settings(self.active_page_index);
                        }
                    });
                }
            });
    }

    fn render_page_tab_buttons(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        for (idx, page) in self.config.pages.iter().enumerate() {
            let active = self.active_page_index == idx;
            let (fill, fg, stroke) = if active {
                (
                    palette.primary_container,
                    palette.on_primary_container,
                    egui::Stroke::new(1.0, palette.primary),
                )
            } else {
                (
                    palette.surface_container_high,
                    palette.on_surface_variant,
                    egui::Stroke::NONE,
                )
            };
            if theme::pill_button(
                ui,
                egui::RichText::new(&page.name).size(TYPE_LABEL_LG).strong(),
                fill,
                fg,
                stroke,
            )
            .clicked()
            {
                self.active_page_index = idx;
            }
        }

        if icons::icon_text_pill_button(
            ui,
            Some(Icon::Plus),
            "Page",
            None,
            TYPE_LABEL_SM,
            true,
            palette.surface_container,
            palette.primary,
            egui::Stroke::new(1.0, palette.outline_variant),
        )
        .clicked()
        {
            self.add_page(None);
        }
    }
}

fn banner_frame(fill: egui::Color32, stroke: egui::Stroke) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(egui::CornerRadius::same(SHAPE_MD))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .outer_margin(egui::Margin {
            left: 16,
            right: 16,
            top: 4,
            bottom: 4,
        })
}
