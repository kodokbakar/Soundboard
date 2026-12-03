use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS,
    NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWLP_USERDATA, GetCursorPos, IDI_APPLICATION, LoadIconW, MF_STRING,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONUP,
    WM_NCCREATE, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};
#[cfg(target_pointer_width = "64")]
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};
#[cfg(target_pointer_width = "32")]
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, SetWindowLongW};
use windows::core::{Error, PCWSTR, Result, w};

const CLASS_NAME: PCWSTR = w!("SoundboardTrayNotifications");
const ICON_ID: u32 = 1;
const ICON_MESSAGE: u32 = WM_APP + 1;
const MENU_TOGGLE: usize = 1;
const MENU_SILENCE: usize = 2;
const MENU_EXIT: usize = 3;

static CLASS: OnceLock<Result<u16>> = OnceLock::new();

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Action {
    Show,
    Toggle,
    Silence,
    Exit,
    TaskbarCreated,
}

struct CallbackState {
    ctx: egui::Context,
    actions: Sender<Action>,
    taskbar_created: u32,
    version_4: Cell<bool>,
    menu_open: Cell<bool>,
}

impl CallbackState {
    fn send(&self, action: Action) {
        if self.actions.send(action).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub(super) struct TrayIcon {
    hwnd: HWND,
    // Keep the window procedure's user-data pointer alive through destruction.
    callback: Rc<CallbackState>,
    actions: Receiver<Action>,
    data: NOTIFYICONDATAW,
}

impl TrayIcon {
    pub(super) fn new(ctx: egui::Context) -> Result<Self> {
        let (actions_tx, actions) = mpsc::channel();
        // SAFETY: all handles are created and used on the event-loop thread.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(PCWSTR::null())?.0);
            let class = CLASS.get_or_init(|| {
                let atom = RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance,
                    lpszClassName: CLASS_NAME,
                    ..Default::default()
                });
                if atom == 0 {
                    Err(Error::from_thread())
                } else {
                    Ok(atom)
                }
            });
            class.as_ref().map_err(Clone::clone)?;
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar_created == 0 {
                return Err(Error::from_thread());
            }
            // Resource 1 is the embedded application icon. LoadIconW returns a
            // shared handle. Use the system icon when the resource compiler is absent.
            let icon = LoadIconW(Some(instance), PCWSTR(std::ptr::without_provenance(1)))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
            let callback = Rc::new(CallbackState {
                ctx,
                actions: actions_tx,
                taskbar_created,
                version_4: Cell::new(false),
                menu_open: Cell::new(false),
            });
            // A hidden top-level window receives Explorer's taskbar broadcast.
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS_NAME,
                w!("Soundboard Tray"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                Some(Rc::as_ptr(&callback).cast()),
            )?;
            let mut tip = [0; 128];
            for (dest, src) in tip.iter_mut().zip("Soundboard".encode_utf16()) {
                *dest = src;
            }
            let tray = Self {
                hwnd,
                callback,
                actions,
                data: NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: ICON_ID,
                    uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
                    uCallbackMessage: ICON_MESSAGE,
                    hIcon: icon,
                    szTip: tip,
                    ..Default::default()
                },
            };
            tray.add_to_taskbar()?;
            Ok(tray)
        }
    }

    pub(super) fn add_to_taskbar(&self) -> Result<()> {
        // SAFETY: self owns a live notification window and data is initialized.
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &self.data).as_bool()
                && !Shell_NotifyIconW(NIM_MODIFY, &self.data).as_bool()
            {
                return Err(Error::from_thread());
            }
            let mut version_data = self.data;
            version_data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.callback
                .version_4
                .set(Shell_NotifyIconW(NIM_SETVERSION, &version_data).as_bool());
        }
        Ok(())
    }

    pub(super) fn next_action(&self) -> Option<Action> {
        self.actions.try_recv().ok()
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        // SAFETY: this is the window's owning thread. Clear the pointer before
        // dropping the Rc, even if DestroyWindow were to fail.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data);
            set_user_data(self.hwnd, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: Windows supplies a CREATESTRUCTW for WM_NCCREATE. The source Rc
        // lives across creation and later in TrayIcon until user data is cleared.
        unsafe {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            set_user_data(hwnd, create.lpCreateParams as isize);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
    }
    // SAFETY: user data is either zero or a pointer to a live Rc allocation.
    // Pin it across TrackPopupMenu, which runs a nested Windows message loop.
    let callback = unsafe {
        let ptr = get_user_data(hwnd) as *const CallbackState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    if message == callback.taskbar_created {
        callback.send(Action::TaskbarCreated);
        return LRESULT(0);
    }
    if message == WM_CLOSE {
        // Let the app flush state through its normal close path before
        // destroying its only route back from the notification area.
        callback.send(Action::Exit);
        return LRESULT(0);
    }
    if message == ICON_MESSAGE {
        let code = lparam.0 as u32 & 0xffff;
        let keyboard_select = NIN_SELECT | NINF_KEY;
        if code == NIN_SELECT || code == keyboard_select || code == WM_LBUTTONUP {
            callback.send(Action::Show);
        } else if (code == WM_CONTEXTMENU || code == WM_RBUTTONUP)
            && !callback.menu_open.replace(true)
        {
            let position = callback.version_4.get().then_some(POINT {
                x: wparam.0 as i16 as i32,
                y: (wparam.0 >> 16) as i16 as i32,
            });
            // SAFETY: this is the event-loop thread and hwnd is the menu owner.
            let action = unsafe { show_menu(hwnd, position) };
            callback.menu_open.set(false);
            if let Some(action) = action {
                callback.send(action);
            }
        }
        return LRESULT(0);
    }
    // SAFETY: unhandled messages are forwarded with their original parameters.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

unsafe fn get_user_data(hwnd: HWND) -> isize {
    #[cfg(target_pointer_width = "64")]
    unsafe {
        GetWindowLongPtrW(hwnd, GWLP_USERDATA)
    }
    #[cfg(target_pointer_width = "32")]
    unsafe {
        GetWindowLongW(hwnd, GWLP_USERDATA) as isize
    }
}

unsafe fn set_user_data(hwnd: HWND, value: isize) {
    #[cfg(target_pointer_width = "64")]
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, value);
    }
    #[cfg(target_pointer_width = "32")]
    unsafe {
        SetWindowLongW(hwnd, GWLP_USERDATA, value as i32);
    }
}

unsafe fn show_menu(hwnd: HWND, position: Option<POINT>) -> Option<Action> {
    // SAFETY: the caller supplies the tray window on its owning thread.
    unsafe {
        let position = match position {
            Some(position) => position,
            None => {
                let mut position = POINT::default();
                GetCursorPos(&mut position).ok()?;
                position
            }
        };
        let menu = CreatePopupMenu().ok()?;
        let selected = if AppendMenuW(menu, MF_STRING, MENU_TOGGLE, w!("Show / Hide")).is_ok()
            && AppendMenuW(menu, MF_STRING, MENU_SILENCE, w!("Silence All")).is_ok()
            && AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit")).is_ok()
        {
            let _ = SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                position.x,
                position.y,
                None,
                hwnd,
                None,
            )
            .0 as usize;
            // The tray menu needs a posted message to relinquish its modal activation.
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            selected
        } else {
            0
        };
        let _ = DestroyMenu(menu);
        match selected {
            MENU_TOGGLE => Some(Action::Toggle),
            MENU_SILENCE => Some(Action::Silence),
            MENU_EXIT => Some(Action::Exit),
            _ => {
                let _ = Shell_NotifyIconW(
                    NIM_SETFOCUS,
                    &NOTIFYICONDATAW {
                        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: hwnd,
                        uID: ICON_ID,
                        ..Default::default()
                    },
                );
                None
            }
        }
    }
}
