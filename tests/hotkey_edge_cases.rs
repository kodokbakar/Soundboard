use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey};
use soundboard_kb::hotkey::{
    HotkeyAction, HotkeyBackend, HotkeyRegisterError, HotkeyRegistry, format_hotkey_from_egui,
    format_hotkey_from_text, parse_hotkey,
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
fn os_already_registered_and_failed_emit_warnings_without_local_fallback() {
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
    s2.local_hotkey = Some(HotkeyBinding::new("Insert"));
    page.slots = vec![s1, s2];

    let cfg = AppConfig {
        silence_hotkey: Some(HotkeyBinding::new("Escape")),
        silence_local_hotkey: Some(HotkeyBinding::new("Backspace")),
        pages: vec![page],
        ..Default::default()
    };

    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 2);
    assert!(warnings[0].contains("already registered"));
    assert!(warnings[1].contains("os denied"));
    assert!(reg.has_active_global_hotkeys());
    // Only global hotkeys were sent to OS backend (not local Backspace or Insert).
    assert_eq!(state.borrow().registered.len(), 1);
    assert!(state.borrow().registered.contains(&hk_ok));
    assert_eq!(state.borrow().register_calls.len(), 3);

    // Global hotkeys (even failed ones) do NOT match locally.
    assert_eq!(
        reg.match_local(egui::Key::Escape, egui::Modifiers::NONE),
        None
    );
    assert_eq!(
        reg.match_local(
            egui::Key::Num1,
            egui::Modifiers::CTRL | egui::Modifiers::SHIFT
        ),
        None
    );
    assert_eq!(reg.match_local(egui::Key::F9, egui::Modifiers::NONE), None);

    // Local hotkeys match locally!
    assert_eq!(
        reg.match_local(egui::Key::Backspace, egui::Modifiers::NONE),
        Some(HotkeyAction::SilenceAll)
    );
    assert_eq!(
        reg.match_local(egui::Key::Insert, egui::Modifiers::NONE),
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

#[test]
fn parse_aliases_format_and_match_special_and_numpad_keys() {
    assert_eq!(parse_hotkey("ins").unwrap().key, Code::Insert);
    assert_eq!(parse_hotkey("del").unwrap().key, Code::Delete);
    assert_eq!(parse_hotkey("bs").unwrap().key, Code::Backspace);
    assert_eq!(parse_hotkey("bksp").unwrap().key, Code::Backspace);
    assert_eq!(parse_hotkey("back").unwrap().key, Code::Backspace);
    assert_eq!(parse_hotkey("esc").unwrap().key, Code::Escape);
    assert_eq!(parse_hotkey("return").unwrap().key, Code::Enter);
    assert_eq!(parse_hotkey("pgup").unwrap().key, Code::PageUp);
    assert_eq!(parse_hotkey("pgdn").unwrap().key, Code::PageDown);
    assert_eq!(parse_hotkey("Numpad0").unwrap().key, Code::Numpad0);
    assert_eq!(parse_hotkey("np9").unwrap().key, Code::Numpad9);
    assert_eq!(parse_hotkey("Numpad+").unwrap().key, Code::NumpadAdd);
    assert_eq!(parse_hotkey("np+").unwrap().key, Code::NumpadAdd);
    assert_eq!(
        parse_hotkey("Ctrl+Numpad+").unwrap(),
        parse_hotkey("Ctrl+NumpadAdd").unwrap()
    );
    assert_eq!(parse_hotkey("np*").unwrap().key, Code::NumpadMultiply);
    assert_eq!(parse_hotkey("np/").unwrap().key, Code::NumpadDivide);
    assert_eq!(parse_hotkey("np.").unwrap().key, Code::NumpadDecimal);
    assert_eq!(parse_hotkey("np-").unwrap().key, Code::NumpadSubtract);
    assert_eq!(parse_hotkey("npenter").unwrap().key, Code::NumpadEnter);
    assert_eq!(parse_hotkey("np=").unwrap().key, Code::NumpadEqual);
    assert!(parse_hotkey("Ctrl+Del").is_ok());
    assert!(parse_hotkey("Shift+Ins").is_ok());
    assert!(parse_hotkey("Ctrl+").is_err());
    assert!(parse_hotkey("+").is_err());
    assert!(parse_hotkey("Ctrl++").is_err());

    assert_eq!(
        format_hotkey_from_egui(egui::Key::Backspace, egui::Modifiers::NONE).as_deref(),
        Some("Backspace")
    );
    assert_eq!(
        format_hotkey_from_egui(egui::Key::Insert, egui::Modifiers::SHIFT).as_deref(),
        Some("Shift+Insert")
    );
    assert_eq!(
        format_hotkey_from_egui(egui::Key::Delete, egui::Modifiers::CTRL).as_deref(),
        Some("Ctrl+Delete")
    );
    assert_eq!(
        format_hotkey_from_egui(egui::Key::Plus, egui::Modifiers::NONE).as_deref(),
        Some("NumpadAdd")
    );
    assert_eq!(
        format_hotkey_from_text("*", egui::Modifiers::NONE).as_deref(),
        Some("NumpadMultiply")
    );
    assert_eq!(format_hotkey_from_text("a", egui::Modifiers::NONE), None);

    // Local matching for Backspace, Insert, Delete, NumpadMultiply, NumpadDivide, NumpadDecimal
    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "Del");
    s1.local_hotkey = Some(HotkeyBinding::new("Ctrl+Del"));
    let mut s2 = SoundSlot::new("s2", "Mul");
    s2.local_hotkey = Some(HotkeyBinding::new("np*"));
    let mut s3 = SoundSlot::new("s3", "Div");
    s3.local_hotkey = Some(HotkeyBinding::new("np/"));
    let mut s4 = SoundSlot::new("s4", "Dec");
    s4.local_hotkey = Some(HotkeyBinding::new("np."));
    page.slots = vec![s1, s2, s3, s4];

    let cfg = AppConfig {
        silence_local_hotkey: Some(HotkeyBinding::new("bs")),
        pages: vec![page],
        ..Default::default()
    };

    let mut reg = HotkeyRegistry::without_backend();
    let warnings = reg.sync_with_config(&cfg);
    assert!(warnings.is_empty());

    assert_eq!(
        reg.match_local(egui::Key::Backspace, egui::Modifiers::NONE),
        Some(HotkeyAction::SilenceAll)
    );
    assert_eq!(
        reg.match_local(egui::Key::Delete, egui::Modifiers::CTRL),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s1".to_string()
        })
    );
    assert_eq!(
        reg.match_local_text("*", egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s2".to_string()
        })
    );
    assert_eq!(
        reg.match_local(egui::Key::Slash, egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s3".to_string()
        })
    );
    assert_eq!(
        reg.match_local(egui::Key::Period, egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s4".to_string()
        })
    );
}

#[test]
fn shared_global_and_local_hotkey_warns_and_avoids_double_firing() {
    let (backend, state) = FakeHotkeyBackend::new();
    let hk_f1 = parse_hotkey("F1").unwrap();

    let mut page = Page::new("p1", "Main");
    let mut s1 = SoundSlot::new("s1", "Horn");
    s1.hotkey = Some(HotkeyBinding::new("F1"));
    s1.local_hotkey = Some(HotkeyBinding::new("F1"));
    page.slots.push(s1);

    let cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));
    let warnings = reg.sync_with_config(&cfg);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("shares key with"));
    assert!(state.borrow().registered.contains(&hk_f1));

    // When OS backend registered F1 globally, match_local skips it to prevent double-firing.
    assert_eq!(reg.match_local(egui::Key::F1, egui::Modifiers::NONE), None);
}

#[test]
fn local_hotkey_distinguishes_numpad1_from_digit1() {
    let mut page = Page::new("p1", "Main");
    let mut numpad_slot = SoundSlot::new("s_numpad1", "Numpad One");
    numpad_slot.local_hotkey = Some(HotkeyBinding::new("Numpad1"));
    page.slots.push(numpad_slot);

    let mut cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let mut reg = HotkeyRegistry::without_backend();
    let warnings = reg.sync_with_config(&cfg);
    assert!(warnings.is_empty());

    // Pressing main-keyboard '1' (egui::Key::Num1) must NOT trigger a slot bound to "Numpad1".
    assert_eq!(
        reg.match_local(egui::Key::Num1, egui::Modifiers::NONE),
        None
    );

    // Binding both "Numpad1" and "1" must not conflict, and main-keyboard '1' must hit "1", not "Numpad1".
    let mut digit_slot = SoundSlot::new("s_digit1", "Digit One");
    digit_slot.local_hotkey = Some(HotkeyBinding::new("1"));
    cfg.pages[0].slots.push(digit_slot);

    let warnings = reg.sync_with_config(&cfg);
    assert!(warnings.is_empty());
    assert_eq!(
        reg.match_local(egui::Key::Num1, egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_digit1".to_string()
        })
    );
}

#[test]
fn match_local_with_origin_distinguishes_numpad_and_main_keys() {
    let mut page = Page::new("p1", "Main");
    let mut s_np1 = SoundSlot::new("s_np1", "Numpad 1");
    s_np1.local_hotkey = Some(HotkeyBinding::new("Numpad1"));
    let mut s_d1 = SoundSlot::new("s_d1", "Digit 1");
    s_d1.local_hotkey = Some(HotkeyBinding::new("1"));
    let mut s_np_div = SoundSlot::new("s_np_div", "Numpad /");
    s_np_div.local_hotkey = Some(HotkeyBinding::new("NumpadDivide"));
    let mut s_slash = SoundSlot::new("s_slash", "Slash");
    s_slash.local_hotkey = Some(HotkeyBinding::new("Slash"));
    let mut s_np_dec = SoundSlot::new("s_np_dec", "Numpad .");
    s_np_dec.local_hotkey = Some(HotkeyBinding::new("NumpadDecimal"));
    let mut s_period = SoundSlot::new("s_period", "Period");
    s_period.local_hotkey = Some(HotkeyBinding::new("Period"));
    page.slots = vec![s_np1, s_d1, s_np_div, s_slash, s_np_dec, s_period];

    let cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let mut reg = HotkeyRegistry::without_backend();
    let warnings = reg.sync_with_config(&cfg);
    assert!(warnings.is_empty());

    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num1, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_np1".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num1, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_d1".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Slash, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_np_div".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Slash, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_slash".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Period, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_np_dec".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Period, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "s_period".to_string()
        })
    );
}

#[test]
fn global_and_local_numpad_modifiers_and_special_numpad_keys() {
    let (backend, state) = FakeHotkeyBackend::new();
    let mut reg = HotkeyRegistry::with_backend(Box::new(backend));

    let mut page = Page::new("p1", "Main");

    let mut g_np1 = SoundSlot::new("g_np1", "Global Numpad1");
    g_np1.hotkey = Some(HotkeyBinding::new("Numpad1"));
    let mut g_d1 = SoundSlot::new("g_d1", "Global Digit1");
    g_d1.hotkey = Some(HotkeyBinding::new("1"));

    let mut l_ctrl_np1 = SoundSlot::new("l_ctrl_np1", "Ctrl+Numpad1");
    l_ctrl_np1.local_hotkey = Some(HotkeyBinding::new("Ctrl+Numpad1"));
    let mut l_ctrl_d1 = SoundSlot::new("l_ctrl_d1", "Ctrl+1");
    l_ctrl_d1.local_hotkey = Some(HotkeyBinding::new("Ctrl+1"));

    let mut l_np0 = SoundSlot::new("l_np0", "Numpad0");
    l_np0.local_hotkey = Some(HotkeyBinding::new("Numpad0"));
    let mut l_d0 = SoundSlot::new("l_d0", "0");
    l_d0.local_hotkey = Some(HotkeyBinding::new("0"));

    let mut l_np_sub = SoundSlot::new("l_np_sub", "NumpadSubtract");
    l_np_sub.local_hotkey = Some(HotkeyBinding::new("NumpadSubtract"));
    let mut l_minus = SoundSlot::new("l_minus", "Minus");
    l_minus.local_hotkey = Some(HotkeyBinding::new("Minus"));

    let mut l_np_ent = SoundSlot::new("l_np_ent", "NumpadEnter");
    l_np_ent.local_hotkey = Some(HotkeyBinding::new("NumpadEnter"));
    let mut l_enter = SoundSlot::new("l_enter", "Enter");
    l_enter.local_hotkey = Some(HotkeyBinding::new("Enter"));

    let mut l_np_mul = SoundSlot::new("l_np_mul", "NumpadMultiply");
    l_np_mul.local_hotkey = Some(HotkeyBinding::new("NumpadMultiply"));

    page.slots = vec![
        g_np1, g_d1, l_ctrl_np1, l_ctrl_d1, l_np0, l_d0, l_np_sub, l_minus, l_np_ent, l_enter,
        l_np_mul,
    ];

    let cfg = AppConfig {
        pages: vec![page],
        ..Default::default()
    };

    let warnings = reg.sync_with_config(&cfg);
    assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

    {
        let s = state.borrow();
        assert!(s.registered.iter().any(|hk| hk.key == Code::Numpad1));
        assert!(s.registered.iter().any(|hk| hk.key == Code::Digit1));
    }

    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num1, egui::Modifiers::CTRL, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_ctrl_np1".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num1, egui::Modifiers::CTRL, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_ctrl_d1".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num0, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_np0".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Num0, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_d0".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Minus, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_np_sub".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Minus, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_minus".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Enter, egui::Modifiers::NONE, true),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_np_ent".to_string()
        })
    );
    assert_eq!(
        reg.match_local_with_origin(egui::Key::Enter, egui::Modifiers::NONE, false),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_enter".to_string()
        })
    );
    assert_eq!(
        reg.match_local_text("*", egui::Modifiers::NONE),
        Some(HotkeyAction::PlaySlot {
            slot_id: "l_np_mul".to_string()
        })
    );
}
