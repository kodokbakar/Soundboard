use std::path::PathBuf;

use eframe::egui;

use crate::model::resolve_page_grid;
use crate::ui::SoundboardApp;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, SHAPE_PAD_IDLE, SHAPE_PILL, SHAPE_XL, TYPE_BODY_MD,
    TYPE_HEADLINE_SM, TYPE_LABEL_SM, TYPE_TITLE_LG,
};

enum PadChip {
    Static {
        text: String,
        fill: egui::Color32,
        fg: egui::Color32,
        width: f32,
    },
    Relink {
        slot_id: String,
        width: f32,
    },
}

impl PadChip {
    fn width(&self) -> f32 {
        match self {
            Self::Static { width, .. } | Self::Relink { width, .. } => *width,
        }
    }
}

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
                let cell_w = (((avail.x - 1.0) - gap * (cols_f - 1.0)) / cols_f).max(150.0);
                let cell_h = (((avail.y - 1.0) - gap * (rows_f - 1.0)) / rows_f).max(110.0);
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
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                        for row in 0..page.rows {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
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

                                    let corner_radius =
                                        if is_active { SHAPE_MD } else { SHAPE_PAD_IDLE };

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

                                    // Sole allocation into the row's ui so all cells align strictly.
                                    let (card_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(cell_w, cell_h),
                                        egui::Sense::hover(),
                                    );
                                    cell_rects.push((cell_idx, card_rect));

                                    let card_id =
                                        egui::Id::unique(("pad_card", page_idx, cell_idx));
                                    let was_hovered = ui
                                        .ctx()
                                        .read_response(card_id)
                                        .is_some_and(|r| r.hovered());

                                    if ui.is_rect_visible(card_rect) {
                                        let effective_fill = if was_hovered {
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
                                    let subtitle_fg = card_fg.gamma_multiply(0.78);
                                    let mut child_clicked = false;

                                    let card_resp;
                                    if let Some(s) = slot {
                                        let mut chips: Vec<PadChip> = Vec::new();
                                        let measure = |text: &str, pad: f32| -> f32 {
                                            let g = ui.painter().layout_no_wrap(
                                                text.to_string(),
                                                egui::FontId::proportional(TYPE_LABEL_SM),
                                                card_fg,
                                            );
                                            g.size().x + pad
                                        };

                                        if is_paused {
                                            chips.push(PadChip::Static {
                                                width: measure("PAUSED", 16.0),
                                                text: "PAUSED".to_string(),
                                                fill: palette.tertiary,
                                                fg: palette.on_tertiary,
                                            });
                                        } else if is_playing {
                                            chips.push(PadChip::Static {
                                                width: measure("PLAYING", 16.0),
                                                text: "PLAYING".to_string(),
                                                fill: palette.primary,
                                                fg: palette.on_primary,
                                            });
                                        }
                                        match &s.audio_path {
                                            Some(p) if !p.exists() => {
                                                chips.push(PadChip::Static {
                                                    width: measure("MISSING", 16.0),
                                                    text: "MISSING".to_string(),
                                                    fill: palette.error,
                                                    fg: palette.on_error,
                                                });
                                                chips.push(PadChip::Relink {
                                                    slot_id: s.id.clone(),
                                                    width: measure("RELINK", 20.0),
                                                });
                                            }
                                            None => {
                                                chips.push(PadChip::Static {
                                                    width: measure("NO FILE", 16.0),
                                                    text: "NO FILE".to_string(),
                                                    fill: palette.warning_container,
                                                    fg: palette.on_warning_container,
                                                });
                                            }
                                            Some(_) => {}
                                        }
                                        if s.looped {
                                            chips.push(PadChip::Static {
                                                width: measure("LOOP", 16.0),
                                                text: "LOOP".to_string(),
                                                fill: chip_bg,
                                                fg: card_fg,
                                            });
                                        }
                                        if s.stop_others_on_play {
                                            chips.push(PadChip::Static {
                                                width: measure("STOP OTHERS", 16.0),
                                                text: "STOP OTHERS".to_string(),
                                                fill: chip_bg,
                                                fg: card_fg,
                                            });
                                        }
                                        if let Some(hk) = &s.hotkey {
                                            let text = format!("G: {}", hk.shortcut);
                                            chips.push(PadChip::Static {
                                                width: measure(&text, 16.0),
                                                text,
                                                fill: chip_bg,
                                                fg: card_fg,
                                            });
                                        }
                                        if let Some(lhk) = &s.local_hotkey {
                                            let text = format!("L: {}", lhk.shortcut);
                                            chips.push(PadChip::Static {
                                                width: measure(&text, 16.0),
                                                text,
                                                fill: chip_bg,
                                                fg: card_fg,
                                            });
                                        }

                                        let controls_w = if is_playing { 64.0 } else { 0.0 };
                                        let chips_max_w = if is_playing {
                                            (inner_w - controls_w - 8.0).max(40.0)
                                        } else {
                                            inner_w
                                        };

                                        let chip_gap = 5.0_f32;
                                        let mut chip_rows: Vec<Vec<PadChip>> = Vec::new();
                                        let mut current_row: Vec<PadChip> = Vec::new();
                                        let mut current_w = 0.0_f32;
                                        for chip in chips {
                                            let cw = chip.width();
                                            let needed = if current_row.is_empty() {
                                                cw
                                            } else {
                                                current_w + chip_gap + cw
                                            };
                                            if !current_row.is_empty() && needed > chips_max_w {
                                                chip_rows.push(current_row);
                                                current_row = vec![chip];
                                                current_w = cw;
                                            } else {
                                                current_row.push(chip);
                                                current_w = needed;
                                            }
                                        }
                                        if !current_row.is_empty() {
                                            chip_rows.push(current_row);
                                        }

                                        let chips_top_y = if chip_rows.is_empty() {
                                            inner_rect.bottom()
                                        } else {
                                            (inner_rect.bottom()
                                                - (chip_rows.len() as f32 * 22.0 - 2.0))
                                                .max(inner_rect.top() + 44.0)
                                        };

                                        let edit_btn_size = egui::vec2(28.0, 24.0);
                                        let text_max_w =
                                            (inner_w - edit_btn_size.x - 8.0).max(40.0);
                                        let top_rect = egui::Rect::from_min_max(
                                            inner_rect.min,
                                            egui::pos2(
                                                inner_rect.left() + text_max_w,
                                                (chips_top_y - 6.0).max(inner_rect.top() + 28.0),
                                            ),
                                        );

                                        let mut top_ui =
                                            ui.new_child(egui::UiBuilder::new().max_rect(top_rect));
                                        top_ui.set_clip_rect(top_rect.intersect(ui.clip_rect()));
                                        top_ui.label(
                                            egui::RichText::new(&s.label)
                                                .size(TYPE_TITLE_LG)
                                                .strong()
                                                .color(card_fg),
                                        );
                                        top_ui.add_space(4.0);
                                        let subtitle = self.slot_subtitle(s);
                                        top_ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(subtitle)
                                                    .size(TYPE_LABEL_SM)
                                                    .color(subtitle_fg),
                                            )
                                            .truncate(),
                                        );

                                        // Register full-card click target AFTER non-interactive labels, BEFORE child buttons.
                                        card_resp =
                                            ui.interact(card_rect, card_id, egui::Sense::click());

                                        let edit_rect = egui::Rect::from_min_size(
                                            egui::pos2(
                                                inner_rect.right() - edit_btn_size.x,
                                                inner_rect.top(),
                                            ),
                                            edit_btn_size,
                                        );
                                        let mut edit_ui = ui
                                            .new_child(egui::UiBuilder::new().max_rect(edit_rect));
                                        let edit_resp = icons::icon_pill_button(
                                            &mut edit_ui,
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

                                        if !chip_rows.is_empty() {
                                            let chips_rect = egui::Rect::from_min_max(
                                                egui::pos2(inner_rect.left(), chips_top_y),
                                                egui::pos2(
                                                    inner_rect.left() + chips_max_w,
                                                    inner_rect.bottom(),
                                                ),
                                            );
                                            let mut chips_ui = ui.new_child(
                                                egui::UiBuilder::new().max_rect(chips_rect),
                                            );
                                            chips_ui.set_clip_rect(
                                                chips_rect.intersect(ui.clip_rect()),
                                            );
                                            chips_ui.spacing_mut().item_spacing =
                                                egui::vec2(chip_gap, 4.0);
                                            for chip_row in chip_rows {
                                                chips_ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = chip_gap;
                                                    for chip in chip_row {
                                                        match chip {
                                                            PadChip::Static {
                                                                text,
                                                                fill,
                                                                fg,
                                                                ..
                                                            } => {
                                                                theme::pill_chip(
                                                                    ui, &text, fill, fg,
                                                                );
                                                            }
                                                            PadChip::Relink { slot_id, .. } => {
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
                                                                                slot_id, path,
                                                                            ),
                                                                        );
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                });
                                            }
                                        }

                                        if is_playing {
                                            let controls_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    inner_rect.right() - controls_w,
                                                    inner_rect.bottom() - 24.0,
                                                ),
                                                egui::vec2(controls_w, 24.0),
                                            );
                                            let mut controls_ui = ui.new_child(
                                                egui::UiBuilder::new().max_rect(controls_rect),
                                            );
                                            controls_ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                let pause_icon = if is_paused {
                                                    Icon::Play
                                                } else {
                                                    Icon::Pause
                                                };
                                                let pause_tip =
                                                    if is_paused { "Resume" } else { "Pause" };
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
                                                    action =
                                                        Some(GridAction::TogglePause(s.id.clone()));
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
                                                    action = Some(GridAction::Stop(s.id.clone()));
                                                }
                                            });
                                        }
                                    } else {
                                        let mut empty_ui = ui
                                            .new_child(egui::UiBuilder::new().max_rect(inner_rect));
                                        empty_ui
                                            .set_clip_rect(inner_rect.intersect(ui.clip_rect()));
                                        empty_ui.label(
                                            egui::RichText::new("+ Click or Drop Audio")
                                                .size(TYPE_TITLE_LG)
                                                .strong()
                                                .color(card_fg),
                                        );
                                        empty_ui.add_space(4.0);
                                        empty_ui.label(
                                            egui::RichText::new(format!("Slot {}", cell_idx + 1))
                                                .size(TYPE_LABEL_SM)
                                                .color(subtitle_fg),
                                        );
                                        card_resp =
                                            ui.interact(card_rect, card_id, egui::Sense::click());
                                    }

                                    if card_resp.clicked() && !child_clicked {
                                        if let Some(s) = slot
                                            && s.audio_path.is_some()
                                        {
                                            action = Some(GridAction::Play(s.id.clone()));
                                        } else if let Some(path) = Self::pick_audio_file() {
                                            action =
                                                Some(GridAction::AssignPickedFile(cell_idx, path));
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
                            });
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
