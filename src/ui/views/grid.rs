use std::path::PathBuf;

use eframe::egui;

use crate::model::resolve_page_grid;
use crate::ui::SoundboardApp;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, SHAPE_PAD_IDLE, SHAPE_PILL, SHAPE_XL, TYPE_BODY_MD,
    TYPE_HEADLINE_SM, TYPE_LABEL_SM, TYPE_TITLE_LG,
};

impl SoundboardApp {
    pub(in crate::ui) fn render_central_grid(&mut self, ui: &mut egui::Ui, palette: &M3Palette) {
        let central_frame = egui::Frame::central_panel(ui.style())
            .fill(palette.surface)
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 6,
                bottom: 16,
            });

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ui, |ui| {
                if self.config.pages.is_empty() {
                    ui.centered_and_justified(|ui| {
                        egui::Frame::new()
                            .fill(palette.surface_container)
                            .stroke(egui::Stroke::new(1.0, palette.outline_variant))
                            .corner_radius(egui::CornerRadius::same(SHAPE_XL))
                            .inner_margin(egui::Margin::same(28))
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        egui::RichText::new("No pages yet")
                                            .size(TYPE_HEADLINE_SM)
                                            .strong()
                                            .color(palette.on_surface),
                                    );
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Create a page to start adding sound pads.",
                                        )
                                        .size(TYPE_BODY_MD)
                                        .color(palette.on_surface_variant),
                                    );
                                    ui.add_space(14.0);
                                    if theme::pill_button(
                                        ui,
                                        egui::RichText::new("+ Create Page").strong(),
                                        palette.primary,
                                        palette.on_primary,
                                        egui::Stroke::NONE,
                                    )
                                    .clicked()
                                    {
                                        self.add_page(None);
                                    }
                                });
                            });
                    });
                    return;
                }

                if self.active_page_index >= self.config.pages.len() {
                    self.active_page_index = self.config.pages.len() - 1;
                }
                let page_idx = self.active_page_index;

                let (dropped_paths, is_hovering_files, pointer_pos) = ui.ctx().input(|i| {
                    let dropped: Vec<PathBuf> = i
                        .raw
                        .dropped_files
                        .iter()
                        .map(|f| f.path().to_path_buf())
                        .collect();
                    let hovering = !i.raw.hovered_files.is_empty();
                    let pos = i.pointer.hover_pos().or_else(|| i.pointer.interact_pos());
                    (dropped, hovering, pos)
                });

                let page = self.config.pages[page_idx].clone();
                let grid = resolve_page_grid(&page);
                let mut cell_rects: Vec<(u16, egui::Rect)> = Vec::with_capacity(grid.len());

                let avail = ui.available_size();
                let gap = 12.0_f32;
                let cols_f = f32::from(page.cols.max(1));
                let rows_f = f32::from(page.rows.max(1));
                let cell_w = ((avail.x - gap * (cols_f - 1.0)) / cols_f).max(150.0);
                let cell_h = ((avail.y - gap * (rows_f - 1.0)) / rows_f).max(110.0);
                let pad_margin = 16.0_f32;

                enum GridAction {
                    Play(String),
                    TogglePause(String),
                    Stop(String),
                    ToggleLoop(u16),
                    OpenEditor(u16),
                    ClearSlot(u16),
                    AssignPickedFile(u16, PathBuf),
                    RelinkSlot(String, PathBuf),
                }
                let mut action: Option<GridAction> = None;

                egui::ScrollArea::both().show(ui, |ui| {
                    egui::Grid::new("sound_grid")
                        .spacing([gap, gap])
                        .show(ui, |ui| {
                            for row in 0..page.rows {
                                for col in 0..page.cols {
                                    let cell_idx = row * page.cols + col;
                                    let slot = grid
                                        .get(usize::from(cell_idx))
                                        .copied()
                                        .flatten()
                                        .and_then(|s_idx| page.slots.get(s_idx));

                                    let is_playing =
                                        slot.is_some_and(|s| self.playing_slots.contains(&s.id));
                                    let is_paused =
                                        slot.is_some_and(|s| self.paused_slots.contains(&s.id));
                                    let is_active = is_playing || is_paused;
                                    let is_missing = slot.is_some_and(|s| {
                                        s.audio_path.as_ref().is_some_and(|p| !p.exists())
                                    });

                                    let corner_radius = if is_active {
                                        SHAPE_MD
                                    } else {
                                        SHAPE_PAD_IDLE
                                    };

                                    let (card_fill, card_fg, chip_bg, card_stroke) = match slot {
                                        Some(s) => {
                                            if let Some([r, g, b, a]) = s.color {
                                                let bg = egui::Color32::from_rgba_unmultiplied(
                                                    r, g, b, a,
                                                );
                                                let fg = theme::auto_contrast_on_color(bg);
                                                let chip = theme::auto_contrast_chip_bg(bg);
                                                let stroke = if is_paused {
                                                    egui::Stroke::new(2.0, palette.tertiary)
                                                } else if is_playing {
                                                    egui::Stroke::new(2.0, palette.primary)
                                                } else if is_missing {
                                                    egui::Stroke::new(2.0, palette.error)
                                                } else if s.looped || s.trigger_slot_id.is_some() {
                                                    egui::Stroke::new(1.0, palette.secondary)
                                                } else {
                                                    egui::Stroke::new(1.0, palette.outline_variant)
                                                };
                                                (bg, fg, chip, stroke)
                                            } else if is_paused {
                                                (
                                                    palette.tertiary_container,
                                                    palette.on_tertiary_container,
                                                    palette.surface_container_low,
                                                    egui::Stroke::new(2.0, palette.tertiary),
                                                )
                                            } else if is_playing {
                                                (
                                                    palette.primary_container,
                                                    palette.on_primary_container,
                                                    palette.surface_container_low,
                                                    egui::Stroke::new(2.0, palette.primary),
                                                )
                                            } else if is_missing {
                                                (
                                                    palette.error_container,
                                                    palette.on_error_container,
                                                    palette.surface_container_low,
                                                    egui::Stroke::new(2.0, palette.error),
                                                )
                                            } else {
                                                let stroke = if s.looped
                                                    || s.trigger_slot_id.is_some()
                                                {
                                                    egui::Stroke::new(1.0, palette.secondary)
                                                } else {
                                                    egui::Stroke::new(1.0, palette.outline_variant)
                                                };
                                                (
                                                    palette.surface_container_high,
                                                    palette.on_surface,
                                                    palette.surface_container_highest,
                                                    stroke,
                                                )
                                            }
                                        }
                                        None => (
                                            palette.surface_container_low,
                                            palette.on_surface_variant,
                                            palette.surface_container,
                                            egui::Stroke::NONE,
                                        ),
                                    };

                                    let (card_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(cell_w, cell_h),
                                        egui::Sense::hover(),
                                    );
                                    cell_rects.push((cell_idx, card_rect));

                                    // Register full-card click target BEFORE child buttons so child buttons win hit-testing.
                                    let card_resp = ui.interact(
                                        card_rect,
                                        ui.make_persistent_id(("pad_card", page_idx, cell_idx)),
                                        egui::Sense::click(),
                                    );

                                    if ui.is_rect_visible(card_rect) {
                                        let effective_fill = if card_resp.hovered() {
                                            card_fill.gamma_multiply(1.05)
                                        } else {
                                            card_fill
                                        };
                                        ui.painter().rect(
                                            card_rect,
                                            corner_radius,
                                            effective_fill,
                                            card_stroke,
                                            egui::StrokeKind::Inside,
                                        );
                                        if slot.is_none() {
                                            theme::draw_dashed_rounded_rect(
                                                ui.painter(),
                                                card_rect,
                                                f32::from(corner_radius),
                                                egui::Stroke::new(1.0, palette.outline_variant),
                                                6.0,
                                                4.0,
                                            );
                                        }
                                    }

                                    let inner_rect = card_rect.shrink(pad_margin);
                                    let inner_w = inner_rect.width().max(60.0);
                                    let inner_h = inner_rect.height().max(50.0);
                                    let subtitle_fg = card_fg.gamma_multiply(0.78);
                                    let mut child_clicked = false;

                                    if let Some(s) = slot {
                                        let edit_btn_size = egui::vec2(28.0, 24.0);
                                        let text_max_w = (inner_w - edit_btn_size.x - 8.0).max(40.0);
                                        let footer_h = (inner_h * 0.45).clamp(24.0, 46.0);
                                        let top_rect = egui::Rect::from_min_max(
                                            inner_rect.min,
                                            egui::pos2(
                                                inner_rect.left() + text_max_w,
                                                (inner_rect.bottom() - footer_h - 4.0)
                                                    .max(inner_rect.top() + 28.0),
                                            ),
                                        );

                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(top_rect),
                                            |ui| {
                                                ui.set_clip_rect(
                                                    top_rect.intersect(ui.clip_rect()),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&s.label)
                                                        .size(TYPE_TITLE_LG)
                                                        .strong()
                                                        .color(card_fg),
                                                );
                                                ui.add_space(4.0);
                                                let subtitle = self.slot_subtitle(s);
                                                ui.label(
                                                    egui::RichText::new(subtitle)
                                                        .size(TYPE_LABEL_SM)
                                                        .color(subtitle_fg),
                                                );
                                            },
                                        );

                                        let edit_rect = egui::Rect::from_min_size(
                                            egui::pos2(
                                                inner_rect.right() - edit_btn_size.x,
                                                inner_rect.top(),
                                            ),
                                            edit_btn_size,
                                        );
                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(edit_rect),
                                            |ui| {
                                                let edit_resp = icons::icon_pill_button(
                                                    ui,
                                                    Icon::Pencil,
                                                    13.0,
                                                    edit_btn_size,
                                                    chip_bg,
                                                    card_fg,
                                                    egui::Stroke::NONE,
                                                )
                                                .on_hover_text("Edit Slot");
                                                if edit_resp.clicked() {
                                                    child_clicked = true;
                                                    action = Some(GridAction::OpenEditor(cell_idx));
                                                }
                                            },
                                        );

                                        let controls_w = if is_playing { 64.0 } else { 0.0 };
                                        let chips_max_w = if is_playing {
                                            (inner_w - controls_w - 8.0).max(40.0)
                                        } else {
                                            inner_w
                                        };
                                        let chips_rect = egui::Rect::from_min_max(
                                            egui::pos2(
                                                inner_rect.left(),
                                                inner_rect.bottom() - footer_h,
                                            ),
                                            egui::pos2(
                                                inner_rect.left() + chips_max_w,
                                                inner_rect.bottom(),
                                            ),
                                        );

                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(chips_rect),
                                            |ui| {
                                                ui.set_clip_rect(
                                                    chips_rect.intersect(ui.clip_rect()),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::bottom_up(egui::Align::LEFT),
                                                    |ui| {
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.spacing_mut().item_spacing =
                                                                egui::vec2(5.0, 4.0);
                                                            if is_paused {
                                                                theme::pill_chip(
                                                                    ui,
                                                                    "PAUSED",
                                                                    palette.tertiary,
                                                                    palette.on_tertiary,
                                                                );
                                                            } else if is_playing {
                                                                theme::pill_chip(
                                                                    ui,
                                                                    "PLAYING",
                                                                    palette.primary,
                                                                    palette.on_primary,
                                                                );
                                                            }
                                                            match &s.audio_path {
                                                                Some(p) if !p.exists() => {
                                                                    theme::pill_chip(
                                                                        ui,
                                                                        "MISSING",
                                                                        palette.error,
                                                                        palette.on_error,
                                                                    );
                                                                    if pad_action_btn(
                                                                        ui,
                                                                        "RELINK",
                                                                        palette
                                                                            .surface_container_lowest,
                                                                        palette.on_surface,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        child_clicked = true;
                                                                        if let Some(path) =
                                                                            Self::pick_audio_file()
                                                                        {
                                                                            action = Some(
                                                                                GridAction::RelinkSlot(
                                                                                    s.id.clone(),
                                                                                    path,
                                                                                ),
                                                                            );
                                                                        }
                                                                    }
                                                                }
                                                                None => {
                                                                    theme::pill_chip(
                                                                        ui,
                                                                        "NO FILE",
                                                                        palette.warning_container,
                                                                        palette
                                                                            .on_warning_container,
                                                                    );
                                                                }
                                                                Some(_) => {}
                                                            }
                                                            if s.looped {
                                                                theme::pill_chip(
                                                                    ui, "LOOP", chip_bg, card_fg,
                                                                );
                                                            }
                                                            if s.stop_others_on_play {
                                                                theme::pill_chip(
                                                                    ui,
                                                                    "STOP OTHERS",
                                                                    chip_bg,
                                                                    card_fg,
                                                                );
                                                            }
                                                            if let Some(hk) = &s.hotkey {
                                                                theme::pill_chip(
                                                                    ui,
                                                                    &format!(
                                                                        "G: {}",
                                                                        hk.shortcut
                                                                    ),
                                                                    chip_bg,
                                                                    card_fg,
                                                                );
                                                            }
                                                            if let Some(lhk) = &s.local_hotkey {
                                                                theme::pill_chip(
                                                                    ui,
                                                                    &format!(
                                                                        "L: {}",
                                                                        lhk.shortcut
                                                                    ),
                                                                    chip_bg,
                                                                    card_fg,
                                                                );
                                                            }
                                                        });
                                                    },
                                                );
                                            },
                                        );

                                        if is_playing {
                                            let controls_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    inner_rect.right() - controls_w,
                                                    inner_rect.bottom() - 24.0,
                                                ),
                                                egui::vec2(controls_w, 24.0),
                                            );
                                            ui.scope_builder(
                                                egui::UiBuilder::new().max_rect(controls_rect),
                                                |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 4.0;
                                                        let pause_icon = if is_paused {
                                                            Icon::Play
                                                        } else {
                                                            Icon::Pause
                                                        };
                                                        let pause_tip = if is_paused {
                                                            "Resume"
                                                        } else {
                                                            "Pause"
                                                        };
                                                        if icons::icon_pill_button(
                                                            ui,
                                                            pause_icon,
                                                            13.0,
                                                            egui::vec2(30.0, 24.0),
                                                            palette.surface_container_lowest,
                                                            palette.on_surface,
                                                            egui::Stroke::NONE,
                                                        )
                                                        .on_hover_text(pause_tip)
                                                        .clicked()
                                                        {
                                                            child_clicked = true;
                                                            action = Some(GridAction::TogglePause(
                                                                s.id.clone(),
                                                            ));
                                                        }
                                                        if icons::icon_pill_button(
                                                            ui,
                                                            Icon::Square,
                                                            12.0,
                                                            egui::vec2(30.0, 24.0),
                                                            palette.error_container,
                                                            palette.on_error_container,
                                                            egui::Stroke::NONE,
                                                        )
                                                        .on_hover_text("Stop")
                                                        .clicked()
                                                        {
                                                            child_clicked = true;
                                                            action =
                                                                Some(GridAction::Stop(s.id.clone()));
                                                        }
                                                    });
                                                },
                                            );
                                        }
                                    } else {
                                        ui.scope_builder(
                                            egui::UiBuilder::new().max_rect(inner_rect),
                                            |ui| {
                                                ui.set_clip_rect(
                                                    inner_rect.intersect(ui.clip_rect()),
                                                );
                                                ui.label(
                                                    egui::RichText::new("+ Click or Drop Audio")
                                                        .size(TYPE_TITLE_LG)
                                                        .strong()
                                                        .color(card_fg),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "Slot {}",
                                                        cell_idx + 1
                                                    ))
                                                    .size(TYPE_LABEL_SM)
                                                    .color(subtitle_fg),
                                                );
                                            },
                                        );
                                    }

                                    if card_resp.clicked() && !child_clicked {
                                        if let Some(s) = slot
                                            && s.audio_path.is_some()
                                        {
                                            action = Some(GridAction::Play(s.id.clone()));
                                        } else if let Some(path) = Self::pick_audio_file() {
                                            action = Some(GridAction::AssignPickedFile(
                                                cell_idx, path,
                                            ));
                                        }
                                    }

                                    card_resp.context_menu(|ui| {
                                        if ui.button("Edit Slot").clicked() {
                                            action = Some(GridAction::OpenEditor(cell_idx));
                                            ui.close();
                                        }
                                        if ui.button("Pick Audio File...").clicked() {
                                            if let Some(path) = Self::pick_audio_file() {
                                                action = Some(GridAction::AssignPickedFile(
                                                    cell_idx, path,
                                                ));
                                            }
                                            ui.close();
                                        }
                                        if slot.is_some() {
                                            if ui.button("Toggle Loop").clicked() {
                                                action = Some(GridAction::ToggleLoop(cell_idx));
                                                ui.close();
                                            }
                                            if ui.button("Clear Slot").clicked() {
                                                action = Some(GridAction::ClearSlot(cell_idx));
                                                ui.close();
                                            }
                                        }
                                    });

                                    if is_hovering_files
                                        && pointer_pos.is_some_and(|p| card_rect.contains(p))
                                    {
                                        ui.painter().rect_stroke(
                                            card_rect,
                                            corner_radius,
                                            egui::Stroke::new(2.5, palette.primary),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                }
                                ui.end_row();
                            }
                        });
                });

                if let Some(act) = action {
                    match act {
                        GridAction::Play(id) => self.play_slot(&id),
                        GridAction::TogglePause(id) => self.toggle_pause_resume(&id),
                        GridAction::Stop(id) => self.stop_slot(&id),
                        GridAction::ToggleLoop(cell) => self.toggle_slot_loop(page_idx, cell),
                        GridAction::OpenEditor(cell) => self.open_slot_editor(page_idx, cell),
                        GridAction::ClearSlot(cell) => self.request_clear_slot(page_idx, cell),
                        GridAction::AssignPickedFile(cell, path) => {
                            self.assign_audio_file_to_cell(page_idx, cell, path);
                        }
                        GridAction::RelinkSlot(id, path) => {
                            let _ = self.relink_slot_audio(&id, path);
                        }
                    }
                }

                if !dropped_paths.is_empty()
                    && let Some(pos) = pointer_pos
                    && let Some(&(target_cell, _)) =
                        cell_rects.iter().find(|(_, rect)| rect.contains(pos))
                {
                    let total_cells = page.rows.saturating_mul(page.cols);
                    for (offset, path) in dropped_paths.into_iter().enumerate() {
                        let Some(cell) = target_cell.checked_add(offset as u16) else {
                            break;
                        };
                        if cell >= total_cells {
                            break;
                        }
                        self.assign_audio_file_to_cell(page_idx, cell, path);
                    }
                }
            });
    }

    fn slot_subtitle(&self, slot: &crate::model::SoundSlot) -> String {
        let Some(path) = &slot.audio_path else {
            return "No audio file".to_string();
        };
        let filename = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        if !path.exists() {
            return format!("Missing: {filename}");
        }
        if let Some(target_id) = &slot.trigger_slot_id
            && let Some(target_label) = self.config.pages.iter().find_map(|p| {
                p.slots
                    .iter()
                    .find(|s| &s.id == target_id)
                    .map(|s| s.label.as_str())
            })
        {
            return format!("{filename} · Chains -> {target_label}");
        }
        let vol = (slot.volume * 100.0).round() as u32;
        format!("{filename} · {vol}%")
    }
}

fn pad_action_btn(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(TYPE_LABEL_SM).color(fg))
            .fill(fill)
            .stroke(egui::Stroke::NONE)
            .corner_radius(egui::CornerRadius::same(SHAPE_PILL))
            .min_size(egui::vec2(0.0, 20.0)),
    )
}
