use std::collections::{HashMap, VecDeque};
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{
    Error as GlobalHotkeyError, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};

use crate::model::AppConfig;

type HotkeyWakeCallback = Arc<dyn Fn() + Send + Sync>;

struct GlobalHotkeyBridge {
    events: Mutex<VecDeque<GlobalHotKeyEvent>>,
    wake: Mutex<Option<HotkeyWakeCallback>>,
}

impl GlobalHotkeyBridge {
    fn new() -> Self {
        Self {
            events: Mutex::new(VecDeque::new()),
            wake: Mutex::new(None),
        }
    }

    fn push_event(&self, event: GlobalHotKeyEvent) {
        let is_pressed = event.state == HotKeyState::Pressed;
        {
            let mut guard = self.events.lock().unwrap_or_else(|e| e.into_inner());
            guard.push_back(event);
        }
        if is_pressed {
            let cb = {
                let guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
                guard.clone()
            };
            if let Some(cb) = cb {
                cb();
            }
        }
    }

    fn drain_pressed_ids(&self) -> Vec<u32> {
        let mut guard = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let mut ids = Vec::new();
        while let Some(event) = guard.pop_front() {
            if event.state == HotKeyState::Pressed {
                ids.push(event.id);
            }
        }
        ids
    }

    fn set_wake(&self, wake: Option<HotkeyWakeCallback>) {
        let mut guard = self.wake.lock().unwrap_or_else(|e| e.into_inner());
        *guard = wake;
    }
}

static GLOBAL_HOTKEY_BRIDGE: OnceLock<GlobalHotkeyBridge> = OnceLock::new();
static HANDLER_REGISTERED: OnceLock<()> = OnceLock::new();

pub fn install_global_hotkey_waker(wake: Arc<dyn Fn() + Send + Sync>) {
    let bridge = GLOBAL_HOTKEY_BRIDGE.get_or_init(GlobalHotkeyBridge::new);
    bridge.set_wake(Some(wake));
    HANDLER_REGISTERED.get_or_init(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|event| {
            if let Some(b) = GLOBAL_HOTKEY_BRIDGE.get() {
                b.push_event(event);
            }
        }));
    });
}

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
        if HANDLER_REGISTERED.get().is_some()
            && let Some(bridge) = GLOBAL_HOTKEY_BRIDGE.get()
        {
            return bridge.drain_pressed_ids();
        }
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

pub fn format_hotkey_from_egui_with_origin(
    key: egui::Key,
    modifiers: egui::Modifiers,
    is_numpad: bool,
) -> Option<String> {
    if is_numpad {
        let numpad_name = match key {
            egui::Key::Num0 => Some("Numpad0"),
            egui::Key::Num1 => Some("Numpad1"),
            egui::Key::Num2 => Some("Numpad2"),
            egui::Key::Num3 => Some("Numpad3"),
            egui::Key::Num4 => Some("Numpad4"),
            egui::Key::Num5 => Some("Numpad5"),
            egui::Key::Num6 => Some("Numpad6"),
            egui::Key::Num7 => Some("Numpad7"),
            egui::Key::Num8 => Some("Numpad8"),
            egui::Key::Num9 => Some("Numpad9"),
            egui::Key::Plus => Some("NumpadAdd"),
            egui::Key::Minus => Some("NumpadSubtract"),
            egui::Key::Slash => Some("NumpadDivide"),
            egui::Key::Period => Some("NumpadDecimal"),
            egui::Key::Enter => Some("NumpadEnter"),
            _ => None,
        };
        if let Some(key_name) = numpad_name {
            let mut parts = modifier_prefix(modifiers);
            parts.push(key_name);
            return Some(parts.join("+"));
        }
    }
    format_hotkey_from_egui(key, modifiers)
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

    pub fn match_local_with_origin(
        &self,
        key: egui::Key,
        modifiers: egui::Modifiers,
        is_numpad: bool,
    ) -> Option<HotkeyAction> {
        for (hotkey, action) in &self.local_bindings {
            if self.registered.contains_key(hotkey) {
                continue;
            }
            if modifiers_match(hotkey.mods, modifiers)
                && key_matches_code_with_origin(key, hotkey.key, is_numpad)
            {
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
            | (egui::Key::Num0, Code::Digit0)
            | (egui::Key::Num1, Code::Digit1)
            | (egui::Key::Num2, Code::Digit2)
            | (egui::Key::Num3, Code::Digit3)
            | (egui::Key::Num4, Code::Digit4)
            | (egui::Key::Num5, Code::Digit5)
            | (egui::Key::Num6, Code::Digit6)
            | (egui::Key::Num7, Code::Digit7)
            | (egui::Key::Num8, Code::Digit8)
            | (egui::Key::Num9, Code::Digit9)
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

fn key_matches_code_with_origin(key: egui::Key, code: Code, is_numpad: bool) -> bool {
    if is_numpad {
        matches!(
            (key, code),
            (egui::Key::Num0, Code::Numpad0)
                | (egui::Key::Num1, Code::Numpad1)
                | (egui::Key::Num2, Code::Numpad2)
                | (egui::Key::Num3, Code::Numpad3)
                | (egui::Key::Num4, Code::Numpad4)
                | (egui::Key::Num5, Code::Numpad5)
                | (egui::Key::Num6, Code::Numpad6)
                | (egui::Key::Num7, Code::Numpad7)
                | (egui::Key::Num8, Code::Numpad8)
                | (egui::Key::Num9, Code::Numpad9)
                | (egui::Key::Plus, Code::NumpadAdd)
                | (egui::Key::Minus, Code::NumpadSubtract)
                | (egui::Key::Slash, Code::NumpadDivide)
                | (egui::Key::Period, Code::NumpadDecimal)
                | (egui::Key::Enter, Code::NumpadEnter)
        )
    } else {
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
                | (egui::Key::Num0, Code::Digit0)
                | (egui::Key::Num1, Code::Digit1)
                | (egui::Key::Num2, Code::Digit2)
                | (egui::Key::Num3, Code::Digit3)
                | (egui::Key::Num4, Code::Digit4)
                | (egui::Key::Num5, Code::Digit5)
                | (egui::Key::Num6, Code::Digit6)
                | (egui::Key::Num7, Code::Digit7)
                | (egui::Key::Num8, Code::Digit8)
                | (egui::Key::Num9, Code::Digit9)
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
                | (egui::Key::Enter, Code::Enter)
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
                | (egui::Key::Minus, Code::Minus)
                | (egui::Key::Plus | egui::Key::Equals, Code::Equal)
                | (egui::Key::OpenBracket, Code::BracketLeft)
                | (egui::Key::CloseBracket, Code::BracketRight)
        )
    }
}

#[cfg(windows)]
mod win_numpad {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::ffi::c_void;

    use eframe::egui;

    const WH_KEYBOARD: i32 = 2;
    const HC_ACTION: i32 = 0;
    const MAX_QUEUED_ORIGINS: usize = 64;

    type HookProc = Option<unsafe extern "system" fn(i32, usize, isize) -> isize>;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowsHookExW(
            id_hook: i32,
            lpfn: HookProc,
            hmod: *mut c_void,
            dw_thread_id: u32,
        ) -> *mut c_void;
        fn CallNextHookEx(hhk: *mut c_void, n_code: i32, w_param: usize, l_param: isize) -> isize;
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    thread_local! {
        static HOOK_INSTALLED: Cell<bool> = const { Cell::new(false) };
        static KEY_ORIGINS: RefCell<VecDeque<(egui::Key, bool)>> = const { RefCell::new(VecDeque::new()) };
    }

    fn classify_vk(vk: usize, lparam: isize) -> Option<(egui::Key, bool)> {
        let is_extended = (lparam as usize & 0x0100_0000) != 0;
        match vk {
            0x60 => Some((egui::Key::Num0, true)),
            0x61 => Some((egui::Key::Num1, true)),
            0x62 => Some((egui::Key::Num2, true)),
            0x63 => Some((egui::Key::Num3, true)),
            0x64 => Some((egui::Key::Num4, true)),
            0x65 => Some((egui::Key::Num5, true)),
            0x66 => Some((egui::Key::Num6, true)),
            0x67 => Some((egui::Key::Num7, true)),
            0x68 => Some((egui::Key::Num8, true)),
            0x69 => Some((egui::Key::Num9, true)),
            0x6B => Some((egui::Key::Plus, true)),
            0x6D => Some((egui::Key::Minus, true)),
            0x6E => Some((egui::Key::Period, true)),
            0x6F => Some((egui::Key::Slash, true)),
            0x0D => Some((egui::Key::Enter, is_extended)),
            0x30 => Some((egui::Key::Num0, false)),
            0x31 => Some((egui::Key::Num1, false)),
            0x32 => Some((egui::Key::Num2, false)),
            0x33 => Some((egui::Key::Num3, false)),
            0x34 => Some((egui::Key::Num4, false)),
            0x35 => Some((egui::Key::Num5, false)),
            0x36 => Some((egui::Key::Num6, false)),
            0x37 => Some((egui::Key::Num7, false)),
            0x38 => Some((egui::Key::Num8, false)),
            0x39 => Some((egui::Key::Num9, false)),
            0xBD => Some((egui::Key::Minus, false)),
            0xBE => Some((egui::Key::Period, false)),
            0xBF => Some((egui::Key::Slash, false)),
            0xBB => Some((egui::Key::Equals, false)),
            _ => None,
        }
    }

    unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code == HC_ACTION
            && (lparam as usize & (1usize << 31)) == 0
            && let Some(entry) = classify_vk(wparam, lparam)
        {
            KEY_ORIGINS.with(|q| {
                if let Ok(mut queue) = q.try_borrow_mut() {
                    if queue.len() >= MAX_QUEUED_ORIGINS {
                        queue.pop_front();
                    }
                    queue.push_back(entry);
                }
            });
        }
        unsafe { CallNextHookEx(core::ptr::null_mut(), code, wparam, lparam) }
    }

    pub fn install_hook() {
        HOOK_INSTALLED.with(|installed| {
            if installed.get() {
                return;
            }
            let tid = unsafe { GetCurrentThreadId() };
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_KEYBOARD,
                    Some(keyboard_hook_proc),
                    core::ptr::null_mut(),
                    tid,
                )
            };
            if !hook.is_null() {
                installed.set(true);
            }
        });
    }

    pub fn consume_origin(key: egui::Key) -> bool {
        let queued = KEY_ORIGINS.with(|q| {
            if let Ok(mut queue) = q.try_borrow_mut()
                && let Some(pos) = queue.iter().position(|(k, _)| *k == key)
            {
                return queue.remove(pos).map(|(_, is_numpad)| is_numpad);
            }
            None
        });
        if let Some(is_numpad) = queued {
            return is_numpad;
        }

        let numpad_vk = match key {
            egui::Key::Num0 => Some(0x60),
            egui::Key::Num1 => Some(0x61),
            egui::Key::Num2 => Some(0x62),
            egui::Key::Num3 => Some(0x63),
            egui::Key::Num4 => Some(0x64),
            egui::Key::Num5 => Some(0x65),
            egui::Key::Num6 => Some(0x66),
            egui::Key::Num7 => Some(0x67),
            egui::Key::Num8 => Some(0x68),
            egui::Key::Num9 => Some(0x69),
            egui::Key::Plus => Some(0x6B),
            egui::Key::Minus => Some(0x6D),
            egui::Key::Period => Some(0x6E),
            egui::Key::Slash => Some(0x6F),
            _ => None,
        };
        if let Some(vk) = numpad_vk {
            return unsafe { GetAsyncKeyState(vk) } < 0;
        }
        false
    }

    pub fn clear_origins() {
        KEY_ORIGINS.with(|q| {
            if let Ok(mut queue) = q.try_borrow_mut() {
                queue.clear();
            }
        });
    }
}

pub fn install_windows_numpad_hook() {
    #[cfg(windows)]
    win_numpad::install_hook();
}

pub fn consume_os_key_origin(key: egui::Key) -> bool {
    #[cfg(windows)]
    {
        win_numpad::consume_origin(key)
    }
    #[cfg(not(windows))]
    {
        let _ = key;
        false
    }
}

pub fn clear_os_key_origins() {
    #[cfg(windows)]
    win_numpad::clear_origins();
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

    #[test]
    fn format_hotkey_from_egui_with_origin_distinguishes_numpad_and_main() {
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Num1, egui::Modifiers::NONE, true)
                .as_deref(),
            Some("Numpad1")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Num1, egui::Modifiers::CTRL, true)
                .as_deref(),
            Some("Ctrl+Numpad1")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Num1, egui::Modifiers::NONE, false)
                .as_deref(),
            Some("1")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Slash, egui::Modifiers::NONE, true)
                .as_deref(),
            Some("NumpadDivide")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Slash, egui::Modifiers::NONE, false)
                .as_deref(),
            Some("Slash")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Period, egui::Modifiers::NONE, true)
                .as_deref(),
            Some("NumpadDecimal")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Period, egui::Modifiers::NONE, false)
                .as_deref(),
            Some("Period")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Minus, egui::Modifiers::NONE, true)
                .as_deref(),
            Some("NumpadSubtract")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Minus, egui::Modifiers::NONE, false)
                .as_deref(),
            Some("Minus")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Enter, egui::Modifiers::NONE, true)
                .as_deref(),
            Some("NumpadEnter")
        );
        assert_eq!(
            format_hotkey_from_egui_with_origin(egui::Key::Enter, egui::Modifiers::NONE, false)
                .as_deref(),
            Some("Enter")
        );
    }

    #[test]
    fn global_hotkey_bridge_queues_pressed_ignores_released_and_drops_lock_before_wake() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let bridge = Arc::new(GlobalHotkeyBridge::new());
        let wake_calls = Arc::new(AtomicUsize::new(0));
        let drained_inside_wake = Arc::new(Mutex::new(Vec::new()));

        let bridge_for_cb = Arc::clone(&bridge);
        let wake_calls_cb = Arc::clone(&wake_calls);
        let drained_cb = Arc::clone(&drained_inside_wake);
        bridge.set_wake(Some(Arc::new(move || {
            wake_calls_cb.fetch_add(1, Ordering::SeqCst);
            // Calling drain_pressed_ids and set_wake inside the callback must not deadlock.
            let ids = bridge_for_cb.drain_pressed_ids();
            drained_cb.lock().unwrap().extend(ids);
        })));

        // Released events are queued (and discarded on drain) without invoking wake.
        bridge.push_event(GlobalHotKeyEvent {
            id: 10,
            state: HotKeyState::Released,
        });
        assert_eq!(wake_calls.load(Ordering::SeqCst), 0);

        // Pressed event invokes wake, which drains both the queued Released(10) and Pressed(42).
        bridge.push_event(GlobalHotKeyEvent {
            id: 42,
            state: HotKeyState::Pressed,
        });
        assert_eq!(wake_calls.load(Ordering::SeqCst), 1);
        assert_eq!(*drained_inside_wake.lock().unwrap(), vec![42]);
        assert!(bridge.drain_pressed_ids().is_empty());

        // Replacing the waker switches to the new callback cleanly.
        let wake_calls_2 = Arc::new(AtomicUsize::new(0));
        let wake_calls_2_cb = Arc::clone(&wake_calls_2);
        bridge.set_wake(Some(Arc::new(move || {
            wake_calls_2_cb.fetch_add(1, Ordering::SeqCst);
        })));

        bridge.push_event(GlobalHotKeyEvent {
            id: 99,
            state: HotKeyState::Pressed,
        });
        assert_eq!(wake_calls.load(Ordering::SeqCst), 1);
        assert_eq!(wake_calls_2.load(Ordering::SeqCst), 1);
        assert_eq!(bridge.drain_pressed_ids(), vec![99]);

        // Clearing the waker disables wakeups while still queuing Pressed events.
        bridge.set_wake(None);
        bridge.push_event(GlobalHotKeyEvent {
            id: 100,
            state: HotKeyState::Pressed,
        });
        assert_eq!(wake_calls_2.load(Ordering::SeqCst), 1);
        assert_eq!(bridge.drain_pressed_ids(), vec![100]);
    }
}
