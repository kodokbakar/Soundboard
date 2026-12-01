use eframe::egui;

use crate::model::{INPUT_BUFFER_PRESETS, OUTPUT_BUFFER_PRESETS};
use crate::ui::SoundboardApp;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, SHAPE_PILL, TYPE_BODY_SM, TYPE_HEADLINE_SM, TYPE_LABEL_SM,
    TYPE_TITLE_MD,
};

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
        let mut close_clicked = false;
        let mut next_primary = self.config.audio.output_device.clone();
        let mut toggle_extra: Option<String> = None;
        let mut next_output_buf = self.config.audio.output_buffer_frames;
        let mut next_keep_alive = self.config.audio.keep_alive;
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
        let modal_w = 460.0_f32.min(max_w);
        let scroll_max_h = (avail.height() - 134.0).max(96.0);

        let default_pos = egui::pos2(
            (avail.center().x - 230.0).max(avail.left() + 12.0),
            avail.top() + 8.0,
        );

        egui::Window::new("Audio Routing & Passthrough")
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
                        egui::RichText::new("Audio Routing & Passthrough")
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
                            close_clicked = true;
                        }
                    });
                });
                ui.separator();
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .max_height(scroll_max_h)
                    .show(ui, |ui| {
                        let content_w = ui.available_width().min(modal_w - 44.0);
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 0,
                                right: 14,
                                top: 0,
                                bottom: 0,
                            })
                            .show(ui, |ui| {
                                let inner_w = (content_w - 14.0).max(160.0);
                                let inner_card_w = (inner_w - 26.0).max(160.0);
                                let label_w = if inner_card_w >= 320.0 { 152.0 } else { 96.0 };
                                let ctrl_w = (inner_card_w - label_w - 10.0).max(110.0);

                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);

                            ui.label(
                                egui::RichText::new("Multi-Output Playback")
                                    .size(TYPE_TITLE_MD)
                                    .strong()
                                    .color(palette.on_surface),
                            );
                            ui.add_space(4.0);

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

                            egui::Grid::new("routing_multi_output_grid")
                                .num_columns(2)
                                .spacing([10.0, 4.0])
                                .min_col_width(label_w)
                                .show(ui, |ui| {
                                    ui.label("Primary Output");
                                    let primary_label = next_primary
                                        .as_deref()
                                        .or(self.active_output_device.as_deref())
                                        .unwrap_or("System Default");
                                    egui::ComboBox::from_id_salt("routing_primary_output")
                                        .width(ctrl_w.min(260.0))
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
                                    ui.end_row();

                                    ui.label("Additional Outputs");
                                    ui.vertical(|ui| {
                                        if other_outputs.is_empty() {
                                            ui.label(
                                                egui::RichText::new(
                                                    "No additional output devices detected.",
                                                )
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
                                    });
                                    ui.end_row();

                                    ui.label("Output Buffer Size");
                                    let buf_label = next_output_buf
                                        .map(|f| format!("{f} frames"))
                                        .unwrap_or_else(|| "Auto (Default)".to_string());
                                    egui::ComboBox::from_id_salt("routing_output_buffer")
                                        .width(ctrl_w.min(260.0))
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
                                    ui.end_row();

                                    ui.label("Keep Output Awake");
                                    theme::m3_switch(ui, &mut next_keep_alive, palette);
                                    ui.end_row();
                                });

                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(
                                        "Note: Multiple OS output streams run on independent hardware clocks and may drift slightly.",
                                    )
                                    .size(TYPE_LABEL_SM)
                                    .color(palette.on_surface_variant),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(
                                        "Keep Output Awake sends an inaudible signal to prevent Bluetooth/DAC sleep cutoff.",
                                    )
                                    .size(TYPE_LABEL_SM)
                                    .color(palette.on_surface_variant),
                                )
                                .wrap(),
                            );
                        });

                        ui.add_space(6.0);

                        theme::section_card_frame(palette).show(ui, |ui| {
                            ui.set_width(inner_card_w);

                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Mic Input Passthrough")
                                        .size(TYPE_TITLE_MD)
                                        .strong()
                                        .color(palette.on_surface),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (badge_text, badge_fill, badge_fg, badge_stroke) =
                                            if self.passthrough_active {
                                                (
                                                    "Active",
                                                    palette.positive_container,
                                                    palette.on_positive_container,
                                                    egui::Stroke::NONE,
                                                )
                                            } else {
                                                (
                                                    "Inactive",
                                                    palette.surface_container_highest,
                                                    palette.on_surface_variant,
                                                    egui::Stroke::new(1.0, palette.outline_variant),
                                                )
                                            };
                                        egui::Frame::new()
                                            .fill(badge_fill)
                                            .stroke(badge_stroke)
                                            .corner_radius(egui::CornerRadius::same(SHAPE_PILL))
                                            .inner_margin(egui::Margin::symmetric(8, 2))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    egui::RichText::new(badge_text)
                                                        .size(TYPE_LABEL_SM)
                                                        .strong()
                                                        .color(badge_fg),
                                                );
                                            });
                                    },
                                );
                            });
                            ui.add_space(4.0);

                            egui::Grid::new("routing_passthrough_grid")
                                .num_columns(2)
                                .spacing([10.0, 4.0])
                                .min_col_width(label_w)
                                .show(ui, |ui| {
                                    ui.label("Enable Passthrough");
                                    theme::m3_switch(ui, &mut next_pt_enabled, palette);
                                    ui.end_row();

                                    ui.label("Mute Mic");
                                    theme::m3_switch(ui, &mut next_pt_muted, palette);
                                    ui.end_row();

                                    ui.label("Input Device");
                                    let in_label = next_pt_input
                                        .as_deref()
                                        .or(self.passthrough_active_input.as_deref())
                                        .unwrap_or("System Default");
                                    egui::ComboBox::from_id_salt("routing_pt_input")
                                        .width(ctrl_w.min(260.0))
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
                                    ui.end_row();

                                    ui.label("Target Output Devices");
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(
                                                    "When none selected, follows Soundboard outputs.",
                                                )
                                                .size(TYPE_LABEL_SM)
                                                .color(palette.on_surface_variant),
                                            )
                                            .wrap(),
                                        );
                                        if self.available_devices.is_empty() {
                                            ui.label(
                                                egui::RichText::new("No output devices detected.")
                                                    .size(TYPE_LABEL_SM)
                                                    .color(palette.on_surface_variant),
                                            );
                                        } else {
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
                                        }
                                    });
                                    ui.end_row();

                                    ui.label("Input Buffer Size");
                                    let buf_label = next_pt_buf
                                        .map(|f| format!("{f} frames"))
                                        .unwrap_or_else(|| "Auto (Default)".to_string());
                                    egui::ComboBox::from_id_salt("routing_pt_buffer")
                                        .width(ctrl_w.min(260.0))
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
                                    ui.end_row();

                                    ui.label("Passthrough Volume");
                                    let vol_resp = theme::m3_capsule_slider(
                                        ui,
                                        &mut next_pt_vol,
                                        0.0..=1.0,
                                        150.0_f32.min(ctrl_w),
                                        22.0,
                                        palette,
                                    );
                                    if vol_resp.drag_stopped()
                                        || (vol_resp.changed() && !vol_resp.dragged())
                                    {
                                        pt_vol_commit = true;
                                    } else if vol_resp.changed() {
                                        pt_vol_changed = true;
                                    }
                                    ui.end_row();
                                });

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
                                ui.add_space(6.0);
                                egui::Frame::new()
                                    .fill(palette.warning_container)
                                    .stroke(egui::Stroke::new(1.0, palette.warning))
                                    .corner_radius(egui::CornerRadius::same(SHAPE_MD))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(
                                                    "Caution: Routing live mic to your primary speakers can cause audio feedback.",
                                                )
                                                .size(TYPE_BODY_SM)
                                                .color(palette.on_warning_container),
                                            )
                                            .wrap(),
                                        );
                                    });
                            }

                            ui.add_space(4.0);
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
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "Passthrough Status: {status} | Input: {in_str} | Outputs: {out_str}"
                                    ))
                                    .size(TYPE_LABEL_SM)
                                    .color(palette.on_surface_variant),
                                )
                                .wrap(),
                            );
                        });
                            });
                    });

                ui.add_space(4.0);
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2((modal_w - 44.0).max(160.0), 38.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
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
                            close_clicked = true;
                        }
                    },
                );
            });

        if close_clicked {
            open = false;
        }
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
        if next_keep_alive != self.config.audio.keep_alive {
            self.set_output_keep_alive(next_keep_alive);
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
