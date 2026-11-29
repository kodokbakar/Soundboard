use std::path::PathBuf;

use eframe::egui;

use crate::model::resolve_page_grid;
use crate::ui::SoundboardApp;

impl SoundboardApp {
    pub(in crate::ui) fn render_central_grid(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            if self.config.pages.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading("No pages yet");
                        ui.label("Create a page to start adding sound pads.");
                        if ui.button("+ Create Page").clicked() {
                            self.add_page(None);
                        }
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

            enum GridAction {
                Play(String),
                TogglePause(String),
                Stop(String),
                ToggleLoop(u16),
                OpenEditor(u16),
                ClearSlot(u16),
                AssignPickedFile(u16, PathBuf),
            }
            let mut action: Option<GridAction> = None;

            egui::ScrollArea::both().show(ui, |ui| {
                egui::Grid::new("sound_grid")
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        for row in 0..page.rows {
                            for col in 0..page.cols {
                                let cell_idx = row * page.cols + col;
                                let slot = grid
                                    .get(usize::from(cell_idx))
                                    .copied()
                                    .flatten()
                                    .and_then(|s_idx| page.slots.get(s_idx));

                                ui.vertical(|ui| {
                                    let is_playing =
                                        slot.is_some_and(|s| self.playing_slots.contains(&s.id));
                                    let is_paused =
                                        slot.is_some_and(|s| self.paused_slots.contains(&s.id));

                                    let button_text = match slot {
                                        Some(s) => {
                                            let mut tags: Vec<String> = Vec::new();
                                            if is_paused {
                                                tags.push("PAUSED".to_string());
                                            } else if is_playing {
                                                tags.push("PLAYING".to_string());
                                            }
                                            if s.looped {
                                                tags.push("LOOP".to_string());
                                            }
                                            if let Some(hk) = &s.hotkey {
                                                tags.push(format!("G: {}", hk.shortcut));
                                            }
                                            if let Some(lhk) = &s.local_hotkey {
                                                tags.push(format!("L: {}", lhk.shortcut));
                                            }
                                            match &s.audio_path {
                                                Some(p) if !p.exists() => {
                                                    tags.push("MISSING".to_string())
                                                }
                                                None => tags.push("NO FILE".to_string()),
                                                Some(_) => {}
                                            }
                                            if tags.is_empty() {
                                                s.label.clone()
                                            } else {
                                                format!("{}\n[{}]", s.label, tags.join(" | "))
                                            }
                                        }
                                        None => "Empty\n(Click or Drop)".to_string(),
                                    };

                                    let mut btn = egui::Button::new(button_text)
                                        .min_size(egui::vec2(140.0, 80.0));
                                    if let Some(s) = slot
                                        && let Some([r, g, b, a]) = s.color
                                    {
                                        btn = btn.fill(egui::Color32::from_rgba_unmultiplied(
                                            r, g, b, a,
                                        ));
                                    }

                                    let resp = ui.add(btn);
                                    cell_rects.push((cell_idx, resp.rect));

                                    if is_hovering_files
                                        && pointer_pos.is_some_and(|p| resp.rect.contains(p))
                                    {
                                        ui.painter().rect_stroke(
                                            resp.rect,
                                            4.0,
                                            egui::Stroke::new(2.0, egui::Color32::LIGHT_BLUE),
                                            egui::StrokeKind::Inside,
                                        );
                                    }

                                    if resp.clicked() {
                                        if let Some(s) = slot
                                            && s.audio_path.is_some()
                                        {
                                            action = Some(GridAction::Play(s.id.clone()));
                                        } else if let Some(path) = Self::pick_audio_file() {
                                            action =
                                                Some(GridAction::AssignPickedFile(cell_idx, path));
                                        }
                                    }

                                    resp.context_menu(|ui| {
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

                                    if let Some(s) = slot {
                                        ui.horizontal(|ui| {
                                            if is_playing {
                                                let icon = if is_paused { "▶" } else { "⏸" };
                                                if ui.small_button(icon).clicked() {
                                                    action =
                                                        Some(GridAction::TogglePause(s.id.clone()));
                                                }
                                                if ui.small_button("⏹").clicked() {
                                                    action = Some(GridAction::Stop(s.id.clone()));
                                                }
                                            }
                                            let loop_text =
                                                if s.looped { "Loop: On" } else { "Loop" };
                                            if ui.small_button(loop_text).clicked() {
                                                action = Some(GridAction::ToggleLoop(cell_idx));
                                            }
                                            if ui.small_button("Edit").clicked() {
                                                action = Some(GridAction::OpenEditor(cell_idx));
                                            }
                                        });
                                    }
                                });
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
}
