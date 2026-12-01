use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::model::resolve_page_grid;
use crate::ui::SoundboardApp;
use crate::ui::icons::{self, Icon};
use crate::ui::theme::{
    self, M3Palette, SHAPE_MD, SHAPE_PAD_IDLE, SHAPE_XL, TYPE_BODY_MD, TYPE_HEADLINE_SM,
    TYPE_LABEL_SM, TYPE_TITLE_LG,
};

struct ChipLayout {
    galley: Arc<egui::Galley>,
    fill: egui::Color32,
    fg: egui::Color32,
    width: f32,
}

fn layout_pad_chip(
    painter: &egui::Painter,
    text: &str,
    fill: egui::Color32,
    fg: egui::Color32,
) -> ChipLayout {
    let galley = painter.layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(TYPE_LABEL_SM),
        fg,
    );
    let width = galley.size().x + 16.0;
    ChipLayout {
        galley,
        fill,
        fg,
        width,
    }
}

fn paint_pad_chip_at(painter: &egui::Painter, pos: egui::Pos2, chip: ChipLayout) -> egui::Rect {
    let rect = egui::Rect::from_min_size(pos, egui::vec2(chip.width, 20.0));
    painter.rect(
        rect,
        10.0,
        chip.fill,
        egui::Stroke::NONE,
        egui::StrokeKind::Inside,
    );
    let text_pos = egui::pos2(
        rect.left() + 8.0,
        rect.center().y - chip.galley.size().y * 0.5,
    );
    painter.galley(text_pos, chip.galley, chip.fg);
    rect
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
                                    let (brand_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(56.0, 56.0),
                                        egui::Sense::hover(),
                                    );
                                    if ui.is_rect_visible(brand_rect) {
                                        icons::paint_brand_symbol(
                                            ui.painter(),
                                            brand_rect,
                                            palette,
                                        );
                                    }
                                    ui.add_space(12.0);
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
                let pad_margin = if cell_h < 130.0 || cell_w < 170.0 {
                    10.0_f32
                } else {
                    14.0_f32
                };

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
                                        s.audio_path.as_ref().is_some_and(|p| !p.is_file())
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
                                        let edit_btn_size = egui::vec2(28.0, 24.0);
                                        let text_max_w =
                                            (inner_w - edit_btn_size.x - 8.0).max(40.0);
                                        let footer_top_y = inner_rect.bottom() - 24.0;
                                        let top_rect = egui::Rect::from_min_max(
                                            inner_rect.min,
                                            egui::pos2(
                                                inner_rect.left() + text_max_w,
                                                (footer_top_y - 4.0).max(inner_rect.top() + 36.0),
                                            ),
                                        );

                                        let mut top_ui =
                                            ui.new_child(egui::UiBuilder::new().max_rect(top_rect));
                                        top_ui.set_clip_rect(top_rect.intersect(ui.clip_rect()));
                                        top_ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&s.label)
                                                    .size(TYPE_TITLE_LG)
                                                    .strong()
                                                    .color(card_fg),
                                            )
                                            .truncate(),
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
                                        let top_content_bottom = top_ui.cursor().min.y;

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

                                        // Metadata chips zone: fixed below subtitle, full inner_w, independent of playback state.
                                        let mut meta_chips: Vec<ChipLayout> = Vec::new();
                                        if s.looped {
                                            meta_chips.push(layout_pad_chip(
                                                ui.painter(),
                                                "LOOP",
                                                chip_bg,
                                                card_fg,
                                            ));
                                        }
                                        if s.stop_others_on_play {
                                            meta_chips.push(layout_pad_chip(
                                                ui.painter(),
                                                "STOP OTHERS",
                                                chip_bg,
                                                card_fg,
                                            ));
                                        }
                                        if let Some(hk) = &s.hotkey {
                                            meta_chips.push(layout_pad_chip(
                                                ui.painter(),
                                                &format!("G: {}", hk.shortcut),
                                                chip_bg,
                                                card_fg,
                                            ));
                                        }
                                        if let Some(lhk) = &s.local_hotkey {
                                            meta_chips.push(layout_pad_chip(
                                                ui.painter(),
                                                &format!("L: {}", lhk.shortcut),
                                                chip_bg,
                                                card_fg,
                                            ));
                                        }

                                        if !meta_chips.is_empty() && ui.is_rect_visible(card_rect) {
                                            let chip_gap = 5.0_f32;
                                            let row_h = 24.0_f32;
                                            let mut meta_rows: Vec<Vec<ChipLayout>> = Vec::new();
                                            let mut cur_row: Vec<ChipLayout> = Vec::new();
                                            let mut cur_w = 0.0_f32;
                                            for chip in meta_chips {
                                                let needed = if cur_row.is_empty() {
                                                    chip.width
                                                } else {
                                                    cur_w + chip_gap + chip.width
                                                };
                                                if !cur_row.is_empty() && needed > inner_w {
                                                    meta_rows.push(cur_row);
                                                    cur_w = chip.width;
                                                    cur_row = vec![chip];
                                                } else {
                                                    cur_w = needed;
                                                    cur_row.push(chip);
                                                }
                                            }
                                            if !cur_row.is_empty() {
                                                meta_rows.push(cur_row);
                                            }

                                            let meta_top_y = top_content_bottom + 8.0;
                                            for (row_idx, chip_row) in
                                                meta_rows.into_iter().enumerate()
                                            {
                                                let y = meta_top_y + row_idx as f32 * row_h;
                                                if y + 20.0 > footer_top_y - 2.0 {
                                                    break;
                                                }
                                                let mut x = inner_rect.left();
                                                for chip in chip_row {
                                                    let w = chip.width;
                                                    paint_pad_chip_at(
                                                        ui.painter(),
                                                        egui::pos2(x, y),
                                                        chip,
                                                    );
                                                    x += w + chip_gap;
                                                }
                                            }
                                        }

                                        // Bottom-left status / missing / no-file footer.
                                        let footer_chip_y = inner_rect.bottom() - 22.0;
                                        let footer_left_x = inner_rect.left();
                                        if is_paused {
                                            let chip = layout_pad_chip(
                                                ui.painter(),
                                                "PAUSED",
                                                palette.tertiary,
                                                palette.on_tertiary,
                                            );
                                            paint_pad_chip_at(
                                                ui.painter(),
                                                egui::pos2(footer_left_x, footer_chip_y),
                                                chip,
                                            );
                                        } else if is_playing {
                                            let chip = layout_pad_chip(
                                                ui.painter(),
                                                "PLAYING",
                                                palette.primary,
                                                palette.on_primary,
                                            );
                                            paint_pad_chip_at(
                                                ui.painter(),
                                                egui::pos2(footer_left_x, footer_chip_y),
                                                chip,
                                            );
                                        } else {
                                            match &s.audio_path {
                                                Some(p) if !p.is_file() => {
                                                    let missing = layout_pad_chip(
                                                        ui.painter(),
                                                        "MISSING",
                                                        palette.error,
                                                        palette.on_error,
                                                    );
                                                    let missing_w = missing.width;
                                                    paint_pad_chip_at(
                                                        ui.painter(),
                                                        egui::pos2(footer_left_x, footer_chip_y),
                                                        missing,
                                                    );
                                                    let relink_x = footer_left_x + missing_w + 5.0;
                                                    let relink_max_w =
                                                        (inner_rect.right() - relink_x).max(0.0);
                                                    if relink_max_w >= 48.0 {
                                                        let relink_rect = egui::Rect::from_min_size(
                                                            egui::pos2(relink_x, footer_chip_y),
                                                            egui::vec2(relink_max_w, 20.0),
                                                        );
                                                        let mut relink_ui = ui.new_child(
                                                            egui::UiBuilder::new()
                                                                .max_rect(relink_rect),
                                                        );
                                                        if pad_action_chip_btn(
                                                            &mut relink_ui,
                                                            "RELINK",
                                                            palette.surface_container_lowest,
                                                            palette.on_surface,
                                                        )
                                                        .clicked()
                                                        {
                                                            child_clicked = true;
                                                            if let Some(path) =
                                                                Self::pick_audio_file()
                                                            {
                                                                action =
                                                                    Some(GridAction::RelinkSlot(
                                                                        s.id.clone(),
                                                                        path,
                                                                    ));
                                                            }
                                                        }
                                                    }
                                                }
                                                None => {
                                                    let chip = layout_pad_chip(
                                                        ui.painter(),
                                                        "NO FILE",
                                                        palette.warning_container,
                                                        palette.on_warning_container,
                                                    );
                                                    paint_pad_chip_at(
                                                        ui.painter(),
                                                        egui::pos2(footer_left_x, footer_chip_y),
                                                        chip,
                                                    );
                                                }
                                                Some(_) => {}
                                            }
                                        }

                                        if is_playing {
                                            let controls_w = 64.0_f32;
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
                        if path.as_os_str().is_empty() || path.is_dir() {
                            continue;
                        }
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
        if !path.is_file() {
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

fn pad_action_chip_btn(
    ui: &mut egui::Ui,
    label: &str,
    fill: egui::Color32,
    fg: egui::Color32,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(TYPE_LABEL_SM),
        fg,
    );
    let w = galley.size().x + 16.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 20.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let active_fill = if resp.hovered() {
            fill.gamma_multiply(1.08)
        } else {
            fill
        };
        ui.painter().rect(
            rect,
            10.0,
            active_fill,
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        let text_pos = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5);
        ui.painter().galley(text_pos, galley, fg);
    }
    resp
}
