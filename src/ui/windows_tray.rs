use std::cell::RefCell;
use std::rc::{Rc, Weak};

use eframe::{App, Frame, egui};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Memory::{
    SETPROCESSWORKINGSETSIZEEX_FLAGS, SetProcessWorkingSetSizeEx,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, IsIconic, IsWindowVisible, SW_SHOWMAXIMIZED, WINDOWPLACEMENT,
    WPF_RESTORETOMAXIMIZED,
};

use super::SoundboardApp;
use crate::model::AppConfig;

mod icon;

use icon::{Action, TrayIcon};

thread_local! {
    static NATIVE_APP: RefCell<Weak<RefCell<SoundboardApp>>> = const { RefCell::new(Weak::new()) };
}

pub(super) struct NativeApp(Rc<RefCell<SoundboardApp>>);

impl NativeApp {
    pub(super) fn new(app: SoundboardApp) -> Self {
        let app = Rc::new(RefCell::new(app));
        NATIVE_APP.with(|entry| *entry.borrow_mut() = Rc::downgrade(&app));
        Self(app)
    }
}

// On Windows, pressed events originate in the hotkey manager's window procedure,
// on the UI thread. The bridge has queued the event and released its locks before
// waking us. A reentrant call can leave it queued for the normal logic pass.
pub(super) fn dispatch_hidden_hotkeys() {
    let _ = NATIVE_APP.try_with(|entry| {
        let app = entry.borrow().upgrade();
        if let Some(app) = app
            && let Ok(mut app) = app.try_borrow_mut()
            && app.tray.is_hidden()
        {
            app.poll_global_hotkeys();
        }
    });
}

impl App for NativeApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.0.borrow_mut().raw_input_hook(ctx, input);
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut Frame) {
        self.0.borrow_mut().logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.0.borrow_mut().ui(ui, frame);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.0.borrow_mut().on_exit(gl);
    }
}

#[derive(Default)]
pub(super) struct Tray {
    icon: Option<TrayIcon>,
    registration_attempted: bool,
    window: WindowState,
}

#[derive(Default)]
enum WindowState {
    #[default]
    Visible,
    Hidden {
        maximized: bool,
        trim_pending: bool,
    },
    Exiting,
}

impl Tray {
    pub(super) fn is_hidden(&self) -> bool {
        matches!(self.window, WindowState::Hidden { .. })
    }

    pub(super) fn filter_close_input(&self, input: &mut egui::RawInput) {
        // Logic-only passes retain raw input until the window renders again.
        // Remove a canceled close so that restoring does not close the board again.
        if self.is_hidden()
            && let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT)
        {
            viewport
                .events
                .retain(|event| *event != egui::ViewportEvent::Close);
        }
    }

    fn should_hide(&self, config: &AppConfig, close_requested: bool, minimized: bool) -> bool {
        self.icon.is_some()
            && matches!(self.window, WindowState::Visible)
            && if close_requested {
                config.close_to_tray
            } else {
                minimized && config.minimize_to_tray
            }
    }

    fn hide(&mut self, ctx: &egui::Context, maximized: bool) {
        self.window = WindowState::Hidden {
            maximized,
            trim_pending: true,
        };
        if maximized {
            // winit reapplies maximization when changing visibility. Clear it
            // before hiding to keep the hidden window minimized for logic-only passes.
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        ctx.request_repaint();
    }

    fn show(&mut self, ctx: &egui::Context) {
        if let WindowState::Hidden { maximized, .. } = self.window {
            self.window = WindowState::Visible;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(maximized));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn exit(&mut self, ctx: &egui::Context) {
        self.window = WindowState::Exiting;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl SoundboardApp {
    pub(super) fn poll_windows_tray(&mut self, ctx: &egui::Context, frame: &Frame) {
        if matches!(self.tray.window, WindowState::Exiting) {
            return;
        }
        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as _);

        if !self.config.minimize_to_tray && !self.config.close_to_tray {
            if self.tray.is_hidden() {
                self.tray.show(ctx);
            }
            self.tray.icon = None;
            self.tray.registration_attempted = false;
            return;
        }

        if !self.tray.registration_attempted {
            self.tray.registration_attempted = true;
            match TrayIcon::new(ctx.clone()) {
                Ok(icon) => self.tray.icon = Some(icon),
                Err(err) => {
                    self.config_warning = Some(format!("Could not add the tray icon: {err}"))
                }
            }
        }

        if let WindowState::Hidden { trim_pending, .. } = &mut self.tray.window
            && std::mem::take(trim_pending)
        {
            // The hide commands have reached winit by this logic pass.
            // SAFETY: the window handle is borrowed from the active frame.
            if unsafe { IsWindowVisible(hwnd) }.as_bool() {
                self.tray.show(ctx);
                self.config_warning = Some("Could not hide the Soundboard window.".into());
                return;
            }
            // SAFETY: GetCurrentProcess returns a pseudo-handle for this process.
            let result = unsafe {
                SetProcessWorkingSetSizeEx(
                    GetCurrentProcess(),
                    usize::MAX,
                    usize::MAX,
                    SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
                )
            };
            if let Err(err) = result {
                self.config_warning = Some(format!("Could not trim Soundboard memory: {err}"));
            }
        }

        let (close_requested, minimized, maximized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.close_requested(),
                viewport.minimized.unwrap_or(false),
                viewport.maximized.unwrap_or(false),
            )
        });

        let mut visibility_changed = false;
        while let Some(action) = self.tray.icon.as_ref().and_then(TrayIcon::next_action) {
            match action {
                Action::Show => {
                    self.tray.show(ctx);
                    visibility_changed = true;
                }
                Action::Toggle => {
                    if self.tray.is_hidden() || minimized {
                        self.tray.show(ctx);
                    } else {
                        self.hide_to_tray(ctx, hwnd, maximized);
                    }
                    visibility_changed = true;
                }
                Action::Silence => self.silence_all(),
                Action::Exit => {
                    self.tray.exit(ctx);
                    return;
                }
                Action::TaskbarCreated => {
                    if let Some(icon) = self.tray.icon.as_ref()
                        && let Err(err) = icon.add_to_taskbar()
                    {
                        self.tray.icon = None;
                        if self.tray.is_hidden() {
                            self.tray.show(ctx);
                        }
                        self.config_warning =
                            Some(format!("Could not restore the tray icon: {err}"));
                        return;
                    }
                }
            }
        }

        if !visibility_changed
            && self
                .tray
                .should_hide(&self.config, close_requested, minimized)
        {
            if close_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.hide_to_tray(ctx, hwnd, maximized);
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context, hwnd: HWND, maximized: bool) {
        self.flush_window_geometry_if_needed(true);
        // SAFETY: the window handle is borrowed from the active frame.
        self.tray
            .hide(ctx, maximized || unsafe { restores_maximized(hwnd) });
    }
}

unsafe fn restores_maximized(hwnd: HWND) -> bool {
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: the caller supplies a live window and placement is initialized.
    unsafe {
        GetWindowPlacement(hwnd, &mut placement).is_ok()
            && (placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
                || (IsIconic(hwnd).as_bool() && placement.flags.contains(WPF_RESTORETOMAXIMIZED)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_hide_restore_and_exit_issue_ordered_commands() {
        use egui::ViewportCommand::{Close, Focus, Maximized, Minimized, Visible};

        let ctx = egui::Context::default();
        let input = egui::RawInput::default();
        let mut tray = Tray::default();
        let hidden = ctx.run_logic(&input, |ctx| tray.hide(ctx, true));
        assert_eq!(
            hidden.viewport_commands[&egui::ViewportId::ROOT],
            [Maximized(false), Minimized(true), Visible(false)]
        );
        let mut close_input = egui::RawInput::default();
        close_input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        tray.filter_close_input(&mut close_input);
        assert!(!close_input.viewport().close_requested());

        let shown = ctx.run_logic(&input, |ctx| tray.show(ctx));
        assert_eq!(
            shown.viewport_commands[&egui::ViewportId::ROOT],
            [Visible(true), Minimized(false), Maximized(true), Focus]
        );
        let exited = ctx.run_logic(&input, |ctx| tray.exit(ctx));
        assert_eq!(exited.viewport_commands[&egui::ViewportId::ROOT], [Close]);
        assert!(matches!(tray.window, WindowState::Exiting));
    }

    #[test]
    fn hidden_hotkey_wake_drains_once_and_reentrant_wake_leaves_fallback_input() {
        use std::cell::Cell;

        use global_hotkey::hotkey::HotKey;

        use crate::hotkey::{HotkeyBackend, HotkeyRegisterError, parse_hotkey};
        use crate::model::{HotkeyBinding, Page, SoundSlot};

        struct TestHotkeys {
            pending_id: Rc<Cell<Option<u32>>>,
        }

        impl HotkeyBackend for TestHotkeys {
            fn register(&mut self, _hotkey: HotKey) -> Result<(), HotkeyRegisterError> {
                Ok(())
            }

            fn unregister(&mut self, _hotkey: HotKey) -> Result<(), String> {
                Ok(())
            }

            fn poll_pressed_ids(&self) -> Vec<u32> {
                self.pending_id.take().into_iter().collect()
            }
        }

        let mut board = SoundboardApp::default();
        let pending_id = Rc::new(Cell::new(None));
        let mut page = Page::new("main", "Main");
        let mut slot = SoundSlot::new("sfx", "SFX");
        slot.hotkey = Some(HotkeyBinding::new("F12"));
        page.slots.push(slot);
        board.config.pages.push(page);
        board.set_hotkey_backend(Box::new(TestHotkeys {
            pending_id: Rc::clone(&pending_id),
        }));

        let hotkey_id = parse_hotkey("F12").unwrap().id();
        board.tray.window = WindowState::Hidden {
            maximized: false,
            trim_pending: false,
        };
        let native = NativeApp::new(board);

        pending_id.set(Some(hotkey_id));
        dispatch_hidden_hotkeys();
        assert_eq!(pending_id.get(), None);
        assert!(native.0.borrow_mut().audio_error.take().is_some());
        dispatch_hidden_hotkeys();
        assert!(native.0.borrow().audio_error.is_none());

        pending_id.set(Some(hotkey_id));
        let mut ui = native.0.borrow_mut();
        dispatch_hidden_hotkeys();
        assert_eq!(pending_id.get(), Some(hotkey_id));
        ui.poll_global_hotkeys();
        assert_eq!(pending_id.get(), None);
        assert!(ui.audio_error.is_some());
    }

    #[test]
    fn missing_tray_icon_leaves_standard_window_actions_available() {
        let tray = Tray::default();
        let cfg = AppConfig {
            minimize_to_tray: true,
            close_to_tray: true,
            ..AppConfig::default()
        };
        assert!(!tray.should_hide(&cfg, true, false));
        assert!(!tray.should_hide(&cfg, false, true));
    }
}
