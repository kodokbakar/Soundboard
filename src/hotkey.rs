use std::collections::HashMap;
use std::str::FromStr;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{
    Error as GlobalHotkeyError, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};

use crate::model::AppConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyAction {
    SilenceAll,
    PlaySlot { slot_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyRegisterError {
    AlreadyRegistered,
    Failed(String),
}

pub trait HotkeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), HotkeyRegisterError>;
    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String>;
    fn poll_pressed_ids(&self) -> Vec<u32>;
}

pub struct OsHotkeyBackend {
    manager: GlobalHotKeyManager,
}

impl OsHotkeyBackend {
    pub fn new() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|err| format!("Failed to initialize global hotkey manager: {err}"))?;
        Ok(Self { manager })
    }
}

impl HotkeyBackend for OsHotkeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), HotkeyRegisterError> {
        self.manager.register(hotkey).map_err(|err| match err {
            GlobalHotkeyError::AlreadyRegistered(_) => HotkeyRegisterError::AlreadyRegistered,
            other => HotkeyRegisterError::Failed(other.to_string()),
        })
    }

    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String> {
        self.manager
            .unregister(hotkey)
            .map_err(|err| err.to_string())
    }

    fn poll_pressed_ids(&self) -> Vec<u32> {
        let mut ids = Vec::new();
        let receiver = GlobalHotKeyEvent::receiver();
        while let Ok(event) = receiver.try_recv() {
            if event.state == HotKeyState::Pressed {
                ids.push(event.id);
            }
        }
        ids
    }
}

pub fn parse_hotkey(shortcut: &str) -> Result<HotKey, String> {
    let trimmed = shortcut.trim();
    if trimmed.is_empty() {
        return Err("Hotkey shortcut cannot be empty.".to_string());
    }
    HotKey::from_str(trimmed).map_err(|err| format!("Invalid hotkey '{trimmed}': {err}"))
}

pub struct HotkeyRegistry {
    backend: Option<Box<dyn HotkeyBackend>>,
    registered: HashMap<HotKey, HotkeyAction>,
    local_bindings: Vec<(HotKey, HotkeyAction)>,
    warnings: Vec<String>,
}

impl HotkeyRegistry {
    pub fn without_backend() -> Self {
        Self {
            backend: None,
            registered: HashMap::new(),
            local_bindings: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn with_backend(backend: Box<dyn HotkeyBackend>) -> Self {
        Self {
            backend: Some(backend),
            registered: HashMap::new(),
            local_bindings: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn set_backend(&mut self, backend: Option<Box<dyn HotkeyBackend>>) {
        if let Some(old_backend) = self.backend.as_mut() {
            for hotkey in self.registered.keys() {
                let _ = old_backend.unregister(*hotkey);
            }
        }
        self.registered.clear();
        self.backend = backend;
    }

    pub fn sync_with_config(&mut self, config: &AppConfig) -> &[String] {
        self.warnings.clear();
        self.local_bindings.clear();

        let mut candidates: Vec<(String, &str, HotkeyAction)> = Vec::new();
        if let Some(silence) = &config.silence_hotkey {
            candidates.push((
                "Silence All".to_string(),
                silence.shortcut.as_str(),
                HotkeyAction::SilenceAll,
            ));
        }

        for page in &config.pages {
            for slot in &page.slots {
                if let Some(hk) = &slot.hotkey {
                    candidates.push((
                        format!("slot '{}' ({})", slot.label, slot.id),
                        hk.shortcut.as_str(),
                        HotkeyAction::PlaySlot {
                            slot_id: slot.id.clone(),
                        },
                    ));
                }
            }
        }

        let mut desired: HashMap<HotKey, HotkeyAction> = HashMap::new();
        let mut desired_order: Vec<(HotKey, String, String, HotkeyAction)> = Vec::new();
        let mut owners: HashMap<HotKey, (String, String)> = HashMap::new();

        for (source_desc, raw_shortcut, action) in candidates {
            let trimmed = raw_shortcut.trim();
            let hotkey = match parse_hotkey(trimmed) {
                Ok(hk) => hk,
                Err(err) => {
                    self.warnings
                        .push(format!("Invalid hotkey for {source_desc}: {err}"));
                    continue;
                }
            };

            if let Some((prev_source, prev_shortcut)) = owners.get(&hotkey) {
                self.warnings.push(format!(
                    "Duplicate hotkey '{trimmed}' for {source_desc} conflicts with {prev_source} ('{prev_shortcut}'); skipped."
                ));
                continue;
            }

            owners.insert(hotkey, (source_desc.clone(), trimmed.to_string()));
            desired.insert(hotkey, action.clone());
            self.local_bindings.push((hotkey, action.clone()));
            desired_order.push((hotkey, source_desc, trimmed.to_string(), action));
        }

        if let Some(backend) = self.backend.as_mut() {
            let to_remove: Vec<HotKey> = self
                .registered
                .keys()
                .filter(|hk| !desired.contains_key(*hk))
                .copied()
                .collect();

            for hk in to_remove {
                if let Err(err) = backend.unregister(hk) {
                    self.warnings
                        .push(format!("Failed to unregister global hotkey: {err}"));
                }
                self.registered.remove(&hk);
            }

            for (hk, existing_action) in &mut self.registered {
                if let Some(new_action) = desired.get(hk)
                    && existing_action != new_action
                {
                    *existing_action = new_action.clone();
                }
            }

            for (hk, source_desc, shortcut, action) in desired_order {
                if self.registered.contains_key(&hk) {
                    continue;
                }
                match backend.register(hk) {
                    Ok(()) => {
                        self.registered.insert(hk, action);
                    }
                    Err(HotkeyRegisterError::AlreadyRegistered) => {
                        self.warnings.push(format!(
                            "Global hotkey '{shortcut}' for {source_desc} is already registered by another application; it will only work when focused."
                        ));
                    }
                    Err(HotkeyRegisterError::Failed(err)) => {
                        self.warnings.push(format!(
                            "Failed to register global hotkey '{shortcut}' for {source_desc}: {err}; it will only work when focused."
                        ));
                    }
                }
            }
        } else {
            self.registered.clear();
        }

        &self.warnings
    }

    pub fn poll_triggered(&self) -> Vec<HotkeyAction> {
        let Some(backend) = &self.backend else {
            return Vec::new();
        };
        backend
            .poll_pressed_ids()
            .into_iter()
            .filter_map(|id| {
                self.registered
                    .iter()
                    .find(|(hk, _)| hk.id() == id)
                    .map(|(_, action)| action.clone())
            })
            .collect()
    }

    pub fn match_local(&self, key: egui::Key, modifiers: egui::Modifiers) -> Option<HotkeyAction> {
        for (hotkey, action) in &self.local_bindings {
            if self.registered.contains_key(hotkey) {
                continue;
            }
            if modifiers_match(hotkey.mods, modifiers) && key_matches_code(key, hotkey.key) {
                return Some(action.clone());
            }
        }
        None
    }

    pub fn has_active_global_hotkeys(&self) -> bool {
        self.backend.is_some() && !self.registered.is_empty()
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

impl Drop for HotkeyRegistry {
    fn drop(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            for hk in self.registered.keys() {
                let _ = backend.unregister(*hk);
            }
        }
        self.registered.clear();
    }
}

fn modifiers_match(hk_mods: Modifiers, egui_mods: egui::Modifiers) -> bool {
    let hk_ctrl = hk_mods.contains(Modifiers::CONTROL);
    let hk_alt = hk_mods.contains(Modifiers::ALT);
    let hk_shift = hk_mods.contains(Modifiers::SHIFT);
    let hk_meta = hk_mods.contains(Modifiers::META);

    hk_ctrl == egui_mods.ctrl
        && hk_alt == egui_mods.alt
        && hk_shift == egui_mods.shift
        && hk_meta == egui_mods.mac_cmd
}

fn key_matches_code(key: egui::Key, code: Code) -> bool {
    matches!(
        (key, code),
        (egui::Key::A, Code::KeyA)
            | (egui::Key::B, Code::KeyB)
            | (egui::Key::C, Code::KeyC)
            | (egui::Key::D, Code::KeyD)
            | (egui::Key::E, Code::KeyE)
            | (egui::Key::F, Code::KeyF)
            | (egui::Key::G, Code::KeyG)
            | (egui::Key::H, Code::KeyH)
            | (egui::Key::I, Code::KeyI)
            | (egui::Key::J, Code::KeyJ)
            | (egui::Key::K, Code::KeyK)
            | (egui::Key::L, Code::KeyL)
            | (egui::Key::M, Code::KeyM)
            | (egui::Key::N, Code::KeyN)
            | (egui::Key::O, Code::KeyO)
            | (egui::Key::P, Code::KeyP)
            | (egui::Key::Q, Code::KeyQ)
            | (egui::Key::R, Code::KeyR)
            | (egui::Key::S, Code::KeyS)
            | (egui::Key::T, Code::KeyT)
            | (egui::Key::U, Code::KeyU)
            | (egui::Key::V, Code::KeyV)
            | (egui::Key::W, Code::KeyW)
            | (egui::Key::X, Code::KeyX)
            | (egui::Key::Y, Code::KeyY)
            | (egui::Key::Z, Code::KeyZ)
            | (egui::Key::Num0, Code::Digit0 | Code::Numpad0)
            | (egui::Key::Num1, Code::Digit1 | Code::Numpad1)
            | (egui::Key::Num2, Code::Digit2 | Code::Numpad2)
            | (egui::Key::Num3, Code::Digit3 | Code::Numpad3)
            | (egui::Key::Num4, Code::Digit4 | Code::Numpad4)
            | (egui::Key::Num5, Code::Digit5 | Code::Numpad5)
            | (egui::Key::Num6, Code::Digit6 | Code::Numpad6)
            | (egui::Key::Num7, Code::Digit7 | Code::Numpad7)
            | (egui::Key::Num8, Code::Digit8 | Code::Numpad8)
            | (egui::Key::Num9, Code::Digit9 | Code::Numpad9)
            | (egui::Key::F1, Code::F1)
            | (egui::Key::F2, Code::F2)
            | (egui::Key::F3, Code::F3)
            | (egui::Key::F4, Code::F4)
            | (egui::Key::F5, Code::F5)
            | (egui::Key::F6, Code::F6)
            | (egui::Key::F7, Code::F7)
            | (egui::Key::F8, Code::F8)
            | (egui::Key::F9, Code::F9)
            | (egui::Key::F10, Code::F10)
            | (egui::Key::F11, Code::F11)
            | (egui::Key::F12, Code::F12)
            | (egui::Key::F13, Code::F13)
            | (egui::Key::F14, Code::F14)
            | (egui::Key::F15, Code::F15)
            | (egui::Key::F16, Code::F16)
            | (egui::Key::F17, Code::F17)
            | (egui::Key::F18, Code::F18)
            | (egui::Key::F19, Code::F19)
            | (egui::Key::F20, Code::F20)
            | (egui::Key::F21, Code::F21)
            | (egui::Key::F22, Code::F22)
            | (egui::Key::F23, Code::F23)
            | (egui::Key::F24, Code::F24)
            | (egui::Key::F25, Code::F25)
            | (egui::Key::F26, Code::F26)
            | (egui::Key::F27, Code::F27)
            | (egui::Key::F28, Code::F28)
            | (egui::Key::F29, Code::F29)
            | (egui::Key::F30, Code::F30)
            | (egui::Key::F31, Code::F31)
            | (egui::Key::F32, Code::F32)
            | (egui::Key::F33, Code::F33)
            | (egui::Key::F34, Code::F34)
            | (egui::Key::F35, Code::F35)
            | (egui::Key::Escape, Code::Escape)
            | (egui::Key::Tab, Code::Tab)
            | (egui::Key::Backspace, Code::Backspace)
            | (egui::Key::Enter, Code::Enter | Code::NumpadEnter)
            | (egui::Key::Space, Code::Space)
            | (egui::Key::Insert, Code::Insert)
            | (egui::Key::Delete, Code::Delete)
            | (egui::Key::Home, Code::Home)
            | (egui::Key::End, Code::End)
            | (egui::Key::PageUp, Code::PageUp)
            | (egui::Key::PageDown, Code::PageDown)
            | (egui::Key::ArrowUp, Code::ArrowUp)
            | (egui::Key::ArrowDown, Code::ArrowDown)
            | (egui::Key::ArrowLeft, Code::ArrowLeft)
            | (egui::Key::ArrowRight, Code::ArrowRight)
            | (egui::Key::Comma, Code::Comma)
            | (egui::Key::Period, Code::Period)
            | (egui::Key::Slash, Code::Slash)
            | (egui::Key::Backslash, Code::Backslash)
            | (egui::Key::Semicolon, Code::Semicolon)
            | (egui::Key::Quote, Code::Quote)
            | (egui::Key::Backtick, Code::Backquote)
            | (egui::Key::Minus, Code::Minus | Code::NumpadSubtract)
            | (egui::Key::Plus, Code::NumpadAdd)
            | (egui::Key::Equals, Code::Equal)
            | (egui::Key::OpenBracket, Code::BracketLeft)
            | (egui::Key::CloseBracket, Code::BracketRight)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HotkeyBinding, Page, SoundSlot};

    #[test]
    fn parse_hotkey_trims_and_rejects_empty() {
        assert!(parse_hotkey("   ").is_err());
        let hk = parse_hotkey("  F1  ").expect("parse F1");
        assert_eq!(hk.key, Code::F1);
        assert_eq!(hk.mods, Modifiers::empty());

        let hk_ctrl = parse_hotkey("Ctrl+Shift+1").expect("parse Ctrl+Shift+1");
        let hk_control = parse_hotkey("control+shift+Digit1").expect("parse control+shift+Digit1");
        assert_eq!(hk_ctrl, hk_control);
    }

    #[test]
    fn match_local_works_without_backend() {
        let mut cfg = AppConfig {
            silence_hotkey: Some(HotkeyBinding::new("Escape")),
            ..Default::default()
        };
        let mut page = Page::new("p1", "Main");
        let mut slot = SoundSlot::new("s1", "Horn");
        slot.hotkey = Some(HotkeyBinding::new("Ctrl+1"));
        page.slots.push(slot);
        cfg.pages.push(page);

        let mut reg = HotkeyRegistry::without_backend();
        let warnings = reg.sync_with_config(&cfg);
        assert!(warnings.is_empty());
        assert!(!reg.has_active_global_hotkeys());

        assert_eq!(
            reg.match_local(egui::Key::Escape, egui::Modifiers::NONE),
            Some(HotkeyAction::SilenceAll)
        );
        assert_eq!(
            reg.match_local(egui::Key::Num1, egui::Modifiers::CTRL),
            Some(HotkeyAction::PlaySlot {
                slot_id: "s1".to_string()
            })
        );
        assert_eq!(
            reg.match_local(egui::Key::Num1, egui::Modifiers::NONE),
            None
        );
    }
}
