use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use eframe::egui;
use global_hotkey::hotkey::HotKey;
use soundboard_kb::hotkey::{
    HotkeyAction, HotkeyBackend, HotkeyRegisterError, HotkeyRegistry, parse_hotkey,
};
use soundboard_kb::model::{AppConfig, HotkeyBinding, Page, SoundSlot};

#[derive(Default)]
struct FakeBackendState {
    registered: HashSet<HotKey>,
    register_calls: Vec<HotKey>,
    unregister_calls: Vec<HotKey>,
    fail_with: HashMap<HotKey, HotkeyRegisterError>,
    fail_unregister: HashSet<HotKey>,
    pressed_ids: Vec<u32>,
}

#[derive(Clone, Default)]
struct FakeHotkeyBackend {
    state: Rc<RefCell<FakeBackendState>>,
}

impl FakeHotkeyBackend {
    fn new() -> (Self, Rc<RefCell<FakeBackendState>>) {
        let state = Rc::new(RefCell::new(FakeBackendState::default()));
        (
            Self {
                state: Rc::clone(&state),
            },
            state,
        )
    }
}

impl HotkeyBackend for FakeHotkeyBackend {
    fn register(&mut self, hotkey: HotKey) -> Result<(), HotkeyRegisterError> {
        let mut s = self.state.borrow_mut();
        s.register_calls.push(hotkey);
        if let Some(err) = s.fail_with.get(&hotkey).cloned() {
            return Err(err);
        }
        s.registered.insert(hotkey);
        Ok(())
    }

    fn unregister(&mut self, hotkey: HotKey) -> Result<(), String> {
        let mut s = self.state.borrow_mut();
        s.unregister_calls.push(hotkey);
        s.registered.remove(&hotkey);
        if s.fail_unregister.contains(&hotkey) {
            return Err("unregister failed".to_string());
        }
        Ok(())
    }

    fn poll_pressed_ids(&self) -> Vec<u32> {
        std::mem::take(&mut self.state.borrow_mut().pressed_ids)
    }
}

#[test]
fn parse_hotkey_handles_whitespace_case_and_invalid_inputs() {
    assert!(parse_hotkey("").is_err());
    assert!(parse_hotkey("   ").is_err());
    assert!(parse_hotkey("NotARealKey+123").is_err());

    let a = parse_hotkey("  Ctrl+1  ").expect("Ctrl+1");
    let b = parse_hotkey("control+Digit1").expect("control+Digit1");
    assert_eq!(a, b);
    assert_eq!(a.id(), b.id());
}

#[test]
fn canonical_duplicate_conflict_keeps_first_and_warns() {
    let (backend, state) = FakeHotkeyBackend::new();
    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));

    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "Horn");
    s1.hotkey = Some(HotkeyBinding::new("Ctrl+1"));
    let mut s2 = SoundSlot::new("s2", "Bell");
    s2.hotkey = Some(HotkeyBinding::new("control+Digit1"));
    page.slots = vec![s1, s2];

    let cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Bell"));
    assert!(warnings[0].contains("Horn"));
    assert_eq!(state.borrow().registered.len(), 1);
    assert_eq!(state.borrow().register_calls.len(), 1);

    let hk = parse_hotkey("Ctrl+1").unwrap();
    state.borrow_mut().pressed_ids.push(hk.id());
    assert_eq!(
        reg.poll_triggered(),
        vec![HotkeyAction::PlaySlot {
            slot_id: "s1".to_string()
        }]
    );
}

#[test]
fn os_already_registered_and_failed_emit_warnings_and_fall_back_to_local() {
    let (backend, state) = FakeHotkeyBackend::new();
    let hk_taken = parse_hotkey("Ctrl+Shift+1").unwrap();
    let hk_fail = parse_hotkey("F9").unwrap();
    let hk_ok = parse_hotkey("Escape").unwrap();

    {
        let mut s = state.borrow_mut();
        s.fail_with
            .insert(hk_taken, HotkeyRegisterError::AlreadyRegistered);
        s.fail_with.insert(
            hk_fail,
            HotkeyRegisterError::Failed("os denied".to_string()),
        );
    }

    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));
    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "Taken");
    s1.hotkey = Some(HotkeyBinding::new("Ctrl+Shift+1"));
    let mut s2 = SoundSlot::new("s2", "Denied");
    s2.hotkey = Some(HotkeyBinding::new("F9"));
    page.slots = vec![s1, s2];

    let cfg = AppConfig {
        silence_hotkey: Some(HotkeyBinding::new("Escape")),
        pages: vec![page],
        ..Default::default()
    };

    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 2);
    assert!(warnings[0].contains("already registered"));
    assert!(warnings[1].contains("os denied"));
    assert!(reg.has_active_global_hotkeys());
    assert_eq!(state.borrow().registered.len(), 1);
    assert!(state.borrow().registered.contains(&hk_ok));

    // OS-registered Escape is skipped by match_local so it doesn't double-fire when focused.
    assert_eq!(
        reg.match_local(egui::Key::Escape, egui::Modifiers::NONE),
        None
    );

    // Failed/AlreadyRegistered hotkeys still match locally!
    assert_eq!(
        reg.match_local(
            egui::Key::Num1,
            egui::Modifiers::CTRL | egui::Modifiers::SHIFT
        ),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s1".to_string()
        })
    );
    assert_eq!(
        reg.match_local(egui::Key::F9, egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s2".to_string()
        })
    );
}

#[test]
fn diffing_sync_updates_actions_unregisters_removed_and_drop_cleans_up() {
    let (backend, state) = FakeHotkeyBackend::new();
    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));

    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "One");
    s1.hotkey = Some(HotkeyBinding::new("F1"));
    let mut s2 = SoundSlot::new("s2", "Two");
    s2.hotkey = Some(HotkeyBinding::new("F2"));
    page.slots = vec![s1, s2];

    let mut cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    reg.sync_with_config(&cfg);
    assert_eq!(state.borrow().register_calls.len(), 2);
    assert_eq!(state.borrow().registered.len(), 2);

    // Re-sync with F1 reassigned to s3, F2 removed, F3 added.
    cfg.pages[0].slots[0].id = "s3".to_string();
    cfg.pages[0].slots[1].hotkey = Some(HotkeyBinding::new("F3"));
    reg.sync_with_config(&cfg);

    let f1 = parse_hotkey("F1").unwrap();
    let f2 = parse_hotkey("F2").unwrap();
    let f3 = parse_hotkey("F3").unwrap();

    // F1 was not re-registered or unregistered; only F2 unregistered and F3 registered.
    assert_eq!(state.borrow().unregister_calls, vec![f2]);
    assert_eq!(state.borrow().register_calls, vec![f1, f2, f3]);

    // Triggering F1 now yields s3.
    state.borrow_mut().pressed_ids.push(f1.id());
    assert_eq!(
        reg.poll_triggered(),
        vec![HotkeyAction::PlaySlot {
            slot_id: "s3".to_string()
        }]
    );

    // Dropping registry unregisters remaining keys (F1 and F3).
    drop(reg);
    assert!(state.borrow().registered.is_empty());
    assert_eq!(state.borrow().unregister_calls.len(), 3);
}

#[test]
fn canonical_duplicate_modifier_order_and_unregister_error_handling() {
    let a = parse_hotkey("Ctrl+Shift+A").expect("Ctrl+Shift+A");
    let b = parse_hotkey("shift+control+KeyA").expect("shift+control+KeyA");
    assert_eq!(a, b);

    let (backend, state) = FakeHotkeyBackend::new();
    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));

    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "Alpha");
    s1.hotkey = Some(HotkeyBinding::new("Ctrl+Shift+A"));
    let mut s2 = SoundSlot::new("s2", "Beta");
    s2.hotkey = Some(HotkeyBinding::new("shift+control+KeyA"));
    page.slots = vec![s1, s2];

    let mut cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Beta"));
    assert_eq!(state.borrow().registered.len(), 1);

    // Force unregister failure when removing the hotkey from config.
    state.borrow_mut().fail_unregister.insert(a);
    cfg.pages[0].slots[0].hotkey = None;
    cfg.pages[0].slots[1].hotkey = None;

    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("Failed to unregister global hotkey"));
    assert!(warnings[0].contains("unregister failed"));
    assert!(!reg.has_active_global_hotkeys());
}
