use eframe::egui;

use crate::hotkey::{
    HotkeyAction, consume_os_key_origin, format_hotkey_from_egui_with_origin,
    format_hotkey_from_text,
};

use super::{HotkeyCaptureTarget, SoundboardApp};

impl SoundboardApp {
    pub(super) fn poll_global_hotkeys(&mut self) {
        for action in self.hotkey_registry.poll_triggered() {
            match action {
                HotkeyAction::SilenceAll => self.silence_all(),
                HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
            }
        }
    }

    pub fn queue_key_origin_for_test(&mut self, key: egui::Key, is_numpad: bool) {
        self.pending_key_origins_for_test
            .push_back((key, is_numpad));
    }

    fn take_key_origin(&mut self, key: egui::Key) -> bool {
        if let Some(pos) = self
            .pending_key_origins_for_test
            .iter()
            .position(|(k, _)| *k == key)
        {
            return self
                .pending_key_origins_for_test
                .remove(pos)
                .map(|(_, is_numpad)| is_numpad)
                .unwrap_or(false);
        }
        consume_os_key_origin(key)
    }

    pub fn handle_hotkey_capture(&mut self, ctx: &egui::Context) -> bool {
        let Some(target) = self.capturing_hotkey else {
            return false;
        };

        let (events, current_mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        let mut captured: Option<String> = None;
        let mut cancelled = false;

        for event in &events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                if *key == egui::Key::Escape
                    && !modifiers.ctrl
                    && !modifiers.alt
                    && !modifiers.shift
                    && !modifiers.mac_cmd
                {
                    cancelled = true;
                    break;
                }
                let is_numpad = self.take_key_origin(*key);
                if let Some(formatted) =
                    format_hotkey_from_egui_with_origin(*key, *modifiers, is_numpad)
                {
                    captured = Some(formatted);
                    break;
                }
            }
        }

        if !cancelled && captured.is_none() {
            for event in &events {
                if let egui::Event::Text(text) = event
                    && let Some(formatted) = format_hotkey_from_text(text, current_mods)
                {
                    captured = Some(formatted);
                    break;
                }
            }
        }

        if cancelled {
            self.capturing_hotkey = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                    )
                });
            });
            ctx.request_repaint();
            return true;
        }

        if let Some(shortcut) = captured {
            match target {
                HotkeyCaptureTarget::GlobalSilence => {
                    if let Err(err) = self.set_silence_hotkey(Some(&shortcut)) {
                        self.hotkey_warnings.push(err);
                    }
                }
                HotkeyCaptureTarget::LocalSilence => {
                    if let Err(err) = self.set_silence_local_hotkey(Some(&shortcut)) {
                        self.hotkey_warnings.push(err);
                    }
                }
                HotkeyCaptureTarget::SlotGlobal => {
                    if let Some(ed) = self.slot_editor.as_mut() {
                        ed.hotkey_text = shortcut;
                        ed.error = None;
                    }
                }
                HotkeyCaptureTarget::SlotLocal => {
                    if let Some(ed) = self.slot_editor.as_mut() {
                        ed.local_hotkey_text = shortcut;
                        ed.error = None;
                    }
                }
            }
            self.capturing_hotkey = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                    )
                });
            });
            ctx.request_repaint();
            return true;
        }

        ctx.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)
                )
            });
        });
        true
    }

    pub(super) fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        if self.page_settings.is_some()
            || self.slot_editor.is_some()
            || self.pending_confirmation.is_some()
            || self.missing_files_modal_open
            || self.available_update.is_some()
            || ctx.any_popup_open()
        {
            return;
        }

        let search_id = egui::Id::unique("quick_search_input");
        let global_silence_id = egui::Id::unique("global_silence_hotkey_input");
        let local_silence_id = egui::Id::unique("local_silence_hotkey_input");
        let search_focused = ctx.memory(|m| m.has_focus(search_id));
        let text_focused = ctx.text_edit_focused();
        let events = ctx.input(|i| i.events.clone());

        // egui's Memory::begin_pass clears focus on Escape before render_ui runs, so also check
        // whether a non-search TextEdit just lost focus to Escape on this frame.
        let escape_pressed = events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                }
            )
        });
        let other_text_edit_had_focus_on_escape = escape_pressed
            && ctx.memory(|m| {
                m.had_focus_last_frame(global_silence_id)
                    || m.had_focus_last_frame(local_silence_id)
            });
        let block_search_nav =
            (text_focused && !search_focused) || other_text_edit_had_focus_on_escape;

        if search_focused || (!block_search_nav && !self.search_query.trim().is_empty()) {
            for event in &events {
                if let egui::Event::Key {
                    key, pressed: true, ..
                } = event
                {
                    match key {
                        egui::Key::ArrowUp => self.move_search_selection(-1),
                        egui::Key::ArrowDown => self.move_search_selection(1),
                        egui::Key::Enter => {
                            if self.play_selected_search_match() {
                                self.clear_search();
                                ctx.memory_mut(|m| m.surrender_focus(search_id));
                            }
                        }
                        egui::Key::Escape => {
                            self.clear_search();
                            ctx.memory_mut(|m| m.surrender_focus(search_id));
                        }
                        _ => {}
                    }
                }
            }
        }

        if text_focused || other_text_edit_had_focus_on_escape {
            return;
        }

        for event in &events {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            {
                let is_numpad = self.take_key_origin(*key);
                if let Some(action) = self
                    .hotkey_registry
                    .match_local_with_origin(*key, *modifiers, is_numpad)
                {
                    match action {
                        HotkeyAction::SilenceAll => self.silence_all(),
                        HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
                    }
                    continue;
                }

                if *key == egui::Key::F && (modifiers.ctrl || modifiers.mac_cmd) && !modifiers.alt {
                    self.focus_search_requested = true;
                    ctx.memory_mut(|m| m.request_focus(search_id));
                    ctx.request_repaint();
                }
            }
        }

        let current_mods = ctx.input(|i| i.modifiers);
        for event in &events {
            if let egui::Event::Text(text) = event
                && let Some(action) = self.hotkey_registry.match_local_text(text, current_mods)
            {
                match action {
                    HotkeyAction::SilenceAll => self.silence_all(),
                    HotkeyAction::PlaySlot { slot_id } => self.play_slot(&slot_id),
                }
            }
        }
    }
}
