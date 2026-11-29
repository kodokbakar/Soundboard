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

fn normalize_hotkey_token(token: &str) -> String {
    match token.to_ascii_lowercase().as_str() {
        "ins" => "Insert".to_string(),
        "del" => "Delete".to_string(),
        "bs" | "bksp" | "back" => "Backspace".to_string(),
        "esc" => "Escape".to_string(),
        "return" => "Enter".to_string(),
        "pgup" => "PageUp".to_string(),
        "pgdn" => "PageDown".to_string(),
        "numpad+" | "num+" | "np+" | "npadd" => "NumpadAdd".to_string(),
        "numpad-" | "num-" | "np-" | "npsubtract" => "NumpadSubtract".to_string(),
        "numpad*" | "num*" | "np*" | "npmultiply" => "NumpadMultiply".to_string(),
        "numpad/" | "num/" | "np/" | "npdivide" => "NumpadDivide".to_string(),
        "numpad." | "num." | "np." | "npdecimal" => "NumpadDecimal".to_string(),
        "numpadenter" | "npenter" => "NumpadEnter".to_string(),
        "numpad=" | "num=" | "np=" => "NumpadEqual".to_string(),
        "np0" | "num0" => "Numpad0".to_string(),
        "np1" | "num1" => "Numpad1".to_string(),
        "np2" | "num2" => "Numpad2".to_string(),
        "np3" | "num3" => "Numpad3".to_string(),
        "np4" | "num4" => "Numpad4".to_string(),
        "np5" | "num5" => "Numpad5".to_string(),
        "np6" | "num6" => "Numpad6".to_string(),
        "np7" | "num7" => "Numpad7".to_string(),
        "np8" | "num8" => "Numpad8".to_string(),
        "np9" | "num9" => "Numpad9".to_string(),
        _ => token.to_string(),
    }
}

pub fn parse_hotkey(shortcut: &str) -> Result<HotKey, String> {
    let trimmed = shortcut.trim();
    if trimmed.is_empty() {
        return Err("Hotkey shortcut cannot be empty.".to_string());
    }

    let mut parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if parts.len() >= 2 && parts.last() == Some(&"") {
        let prev = parts[parts.len() - 2].to_ascii_lowercase();
        if matches!(prev.as_str(), "numpad" | "num" | "np") {
            parts.pop();
            if let Some(last) = parts.last_mut() {
                *last = "NumpadAdd";
            }
        } else {
            return Err(format!("Invalid hotkey '{trimmed}': trailing '+'"));
        }
    }

    if parts.iter().any(|p| p.is_empty()) {
        return Err(format!("Invalid hotkey '{trimmed}': empty key token"));
    }

    let normalized = parts
        .into_iter()
        .map(normalize_hotkey_token)
        .collect::<Vec<_>>()
        .join("+");

    HotKey::from_str(&normalized).map_err(|err| format!("Invalid hotkey '{trimmed}': {err}"))
}

fn modifier_prefix(modifiers: egui::Modifiers) -> Vec<&'static str> {
    let mut parts = Vec::new();
    if modifiers.ctrl {
        parts.push("Ctrl");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    if modifiers.mac_cmd {
        parts.push("Cmd");
    }
    parts
}

pub fn format_hotkey_from_egui(key: egui::Key, modifiers: egui::Modifiers) -> Option<String> {
    let key_name = match key {
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        egui::Key::F13 => "F13",
        egui::Key::F14 => "F14",
        egui::Key::F15 => "F15",
        egui::Key::F16 => "F16",
        egui::Key::F17 => "F17",
        egui::Key::F18 => "F18",
        egui::Key::F19 => "F19",
        egui::Key::F20 => "F20",
        egui::Key::F21 => "F21",
        egui::Key::F22 => "F22",
        egui::Key::F23 => "F23",
        egui::Key::F24 => "F24",
        egui::Key::F25 => "F25",
        egui::Key::F26 => "F26",
        egui::Key::F27 => "F27",
        egui::Key::F28 => "F28",
        egui::Key::F29 => "F29",
        egui::Key::F30 => "F30",
        egui::Key::F31 => "F31",
        egui::Key::F32 => "F32",
        egui::Key::F33 => "F33",
        egui::Key::F34 => "F34",
        egui::Key::F35 => "F35",
        egui::Key::Backspace => "Backspace",
        egui::Key::Insert => "Insert",
        egui::Key::Delete => "Delete",
        egui::Key::Tab => "Tab",
        egui::Key::Enter => "Enter",
        egui::Key::Space => "Space",
        egui::Key::Escape => "Escape",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::ArrowUp => "ArrowUp",
        egui::Key::ArrowDown => "ArrowDown",
        egui::Key::ArrowLeft => "ArrowLeft",
        egui::Key::ArrowRight => "ArrowRight",
        egui::Key::Comma => "Comma",
        egui::Key::Period => "Period",
        egui::Key::Slash => "Slash",
        egui::Key::Backslash => "Backslash",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Quote => "Quote",
        egui::Key::Backtick => "Backquote",
        egui::Key::Minus => "Minus",
        egui::Key::Plus => "NumpadAdd",
        egui::Key::Equals => "Equal",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        _ => return None,
    };

    let mut parts = modifier_prefix(modifiers);
    parts.push(key_name);
    Some(parts.join("+"))
}

pub fn format_hotkey_from_text(text: &str, modifiers: egui::Modifiers) -> Option<String> {
    if text == "*" {
        let mut parts = modifier_prefix(modifiers);
        parts.push("NumpadMultiply");
        Some(parts.join("+"))
    } else {
        None
    }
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

        let mut global_candidates: Vec<(String, &str, HotkeyAction)> = Vec::new();
        if let Some(silence) = &config.silence_hotkey {
            global_candidates.push((
                "Global Silence".to_string(),
                silence.shortcut.as_str(),
                HotkeyAction::SilenceAll,
            ));
        }

        let mut local_candidates: Vec<(String, &str, HotkeyAction)> = Vec::new();
        if let Some(silence_local) = &config.silence_local_hotkey {
            local_candidates.push((
                "Local Silence".to_string(),
                silence_local.shortcut.as_str(),
                HotkeyAction::SilenceAll,
            ));
        }

        for page in &config.pages {
            for slot in &page.slots {
                if let Some(hk) = &slot.hotkey {
                    global_candidates.push((
                        format!("slot '{}' ({}) [global]", slot.label, slot.id),
                        hk.shortcut.as_str(),
                        HotkeyAction::PlaySlot {
                            slot_id: slot.id.clone(),
                        },
                    ));
                }
                if let Some(local_hk) = &slot.local_hotkey {
                    local_candidates.push((
                        format!("slot '{}' ({}) [local]", slot.label, slot.id),
                        local_hk.shortcut.as_str(),
                        HotkeyAction::PlaySlot {
                            slot_id: slot.id.clone(),
                        },
                    ));
                }
            }
        }

        let mut desired: HashMap<HotKey, HotkeyAction> = HashMap::new();
        let mut desired_order: Vec<(HotKey, String, String, HotkeyAction)> = Vec::new();
        let mut global_owners: HashMap<HotKey, (String, String)> = HashMap::new();

        for (source_desc, raw_shortcut, action) in global_candidates {
            let trimmed = raw_shortcut.trim();
            let hotkey = match parse_hotkey(trimmed) {
                Ok(hk) => hk,
                Err(err) => {
                    self.warnings
                        .push(format!("Invalid global hotkey for {source_desc}: {err}"));
                    continue;
                }
            };

            if let Some((prev_source, prev_shortcut)) = global_owners.get(&hotkey) {
                self.warnings.push(format!(
                    "Duplicate global hotkey '{trimmed}' for {source_desc} conflicts with {prev_source} ('{prev_shortcut}'); skipped."
                ));
                continue;
            }

            global_owners.insert(hotkey, (source_desc.clone(), trimmed.to_string()));
            desired.insert(hotkey, action.clone());
            desired_order.push((hotkey, source_desc, trimmed.to_string(), action));
        }

        let mut local_owners: HashMap<HotKey, (String, String)> = HashMap::new();
        for (source_desc, raw_shortcut, action) in local_candidates {
            let trimmed = raw_shortcut.trim();
            let hotkey = match parse_hotkey(trimmed) {
                Ok(hk) => hk,
                Err(err) => {
                    self.warnings
                        .push(format!("Invalid local hotkey for {source_desc}: {err}"));
                    continue;
                }
            };

            if let Some((prev_source, prev_shortcut)) = local_owners.get(&hotkey) {
                self.warnings.push(format!(
                    "Duplicate local hotkey '{trimmed}' for {source_desc} conflicts with {prev_source} ('{prev_shortcut}'); skipped."
                ));
                continue;
            }

            if let Some((global_source, global_shortcut)) = global_owners.get(&hotkey) {
                self.warnings.push(format!(
                    "Local hotkey '{trimmed}' for {source_desc} shares key with {global_source} ('{global_shortcut}'); global hotkey takes precedence while active."
                ));
            }

            local_owners.insert(hotkey, (source_desc, trimmed.to_string()));
            self.local_bindings.push((hotkey, action));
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
                            "Global hotkey '{shortcut}' for {source_desc} could not be registered with the OS (already registered by another application)."
                        ));
                    }
                    Err(HotkeyRegisterError::Failed(err)) => {
                        self.warnings.push(format!(
                            "Global hotkey '{shortcut}' for {source_desc} could not be registered with the OS: {err}."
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

    pub fn match_local_text(&self, text: &str, modifiers: egui::Modifiers) -> Option<HotkeyAction> {
        if text != "*" {
            return None;
        }
        for (hotkey, action) in &self.local_bindings {
            if self.registered.contains_key(hotkey) {
                continue;
            }
            if hotkey.key == Code::NumpadMultiply && modifiers_match(hotkey.mods, modifiers) {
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
            | (egui::Key::Period, Code::Period | Code::NumpadDecimal)
            | (egui::Key::Slash, Code::Slash | Code::NumpadDivide)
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
    fn match_local_works_without_backend_for_local_hotkeys_only() {
        let mut cfg = AppConfig {
            silence_hotkey: Some(HotkeyBinding::new("F10")),
            silence_local_hotkey: Some(HotkeyBinding::new("Escape")),
            ..Default::default()
        };
        let mut page = Page::new("p1", "Main");
        let mut slot = SoundSlot::new("s1", "Horn");
        slot.hotkey = Some(HotkeyBinding::new("F1"));
        slot.local_hotkey = Some(HotkeyBinding::new("Ctrl+1"));
        page.slots.push(slot);
        cfg.pages.push(page);

        let mut reg = HotkeyRegistry::without_backend();
        let warnings = reg.sync_with_config(&cfg);
        assert!(warnings.is_empty());
        assert!(!reg.has_active_global_hotkeys());

        // Global-only hotkeys do NOT match locally.
        assert_eq!(reg.match_local(egui::Key::F10, egui::Modifiers::NONE), None);
        assert_eq!(reg.match_local(egui::Key::F1, egui::Modifiers::NONE), None);

        // Local hotkeys DO match locally.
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

    #[test]
    fn parse_hotkey_supports_special_and_numpad_aliases() {
        assert_eq!(parse_hotkey("ins").unwrap().key, Code::Insert);
        assert_eq!(parse_hotkey("del").unwrap().key, Code::Delete);
        assert_eq!(parse_hotkey("bs").unwrap().key, Code::Backspace);
        assert_eq!(parse_hotkey("bksp").unwrap().key, Code::Backspace);
        assert_eq!(parse_hotkey("Numpad+").unwrap().key, Code::NumpadAdd);
        assert_eq!(
            parse_hotkey("Ctrl+np+").unwrap(),
            parse_hotkey("Ctrl+NumpadAdd").unwrap()
        );
        assert_eq!(parse_hotkey("np*").unwrap().key, Code::NumpadMultiply);
        assert_eq!(parse_hotkey("np0").unwrap().key, Code::Numpad0);
        assert!(parse_hotkey("Ctrl+").is_err());
        assert!(parse_hotkey("+").is_err());
    }
}
