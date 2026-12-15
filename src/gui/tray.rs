//! The icon in the notification area (the "tray"), drawn by Windows.
//!
//! It lives on a thread of its own with a hidden window that gets the icon's messages, so it
//! answers even while eframe's window is hidden. A left click asks for the window, a right
//! click opens a Windows menu ("開く", "終了"), and what happens is handed to the app through
//! the callback given to [`Tray::new`].
//!
//! Only `windows` is used, no tray crate: the app talks to Win32 directly elsewhere too, and a
//! balloon (`NIF_INFO`), which Windows 10 and 11 show as a notification under the app's name,
//! needs no registration of the app, unlike a toast.

use std::cell::RefCell;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos,
    GetMessageW, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
    WM_NULL, WM_APP, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{PCSTR, PCWSTR, w};

/// What the user did with the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Left click, the menu's "開く", or a click on the balloon.
    Show,
    /// The menu's "終了".
    Quit,
}

/// Windows sends the icon's mouse events with this message.
const WM_TRAY: u32 = WM_APP + 1;
/// The app changed the text: show it.
const WM_REFRESH: u32 = WM_APP + 2;
/// `NIN_SELECT | NINF_KEY`: Enter or Space on the focused icon.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;

/// What the icon shows. The app writes it; the tray thread reads it on [`WM_REFRESH`].
#[derive(Default)]
struct Texts {
    /// Shown when the pointer rests on the icon.
    tip: String,
    /// `(title, body)` of a balloon still to be shown.
    balloon: Option<(String, String)>,
}

/// The icon. Dropping it takes the icon away.
pub struct Tray {
    hwnd: isize,
    texts: Arc<Mutex<Texts>>,
    thread: Option<JoinHandle<()>>,
}

/// The tray thread's own: the callback and the texts, for the window procedure.
struct Local {
    on_event: Box<dyn Fn(TrayEvent)>,
    texts: Arc<Mutex<Texts>>,
    icon: HICON,
    /// Sent to every top-level window when Explorer (and the taskbar) starts again.
    taskbar_created: u32,
}

thread_local! {
    static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) };
}

impl Tray {
    /// Puts the icon into the notification area. `None` if Windows does not take it (the
    /// app then quits on close instead of hiding without a way back).
    pub fn new(tip: &str, on_event: impl Fn(TrayEvent) + Send + 'static) -> Option<Tray> {
        let texts = Arc::new(Mutex::new(Texts { tip: tip.to_owned(), balloon: None }));
        let (tx, rx) = mpsc::channel();
        let shared = texts.clone();
        let thread = thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                let hwnd = unsafe { create_window() };
                let icon = unsafe { small_icon() };
                let added = hwnd.as_ref().is_some_and(|&hwnd| {
                    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
                    LOCAL.set(Some(Local { on_event: Box::new(on_event), texts: shared, icon, taskbar_created }));
                    unsafe { add_icon(hwnd) }
                });
                let _ = tx.send(hwnd.filter(|_| added).map(|h| h.0 as isize));
                if added {
                    unsafe { allow_dark_menus() };
                    unsafe { run_messages() };
                }
                let _ = unsafe { DestroyIcon(icon) };
            })
            .ok()?;
        let hwnd = rx.recv().ok().flatten();
        let Some(hwnd) = hwnd else {
            let _ = thread.join();
            return None;
        };
        Some(Tray { hwnd, texts, thread: Some(thread) })
    }

    /// Text shown when the pointer rests on the icon. Cut to what Windows takes.
    pub fn set_tip(&self, tip: &str) {
        let mut texts = self.texts.lock().unwrap();
        if texts.tip != tip {
            texts.tip = tip.to_owned();
            drop(texts);
            self.refresh();
        }
    }

    /// A notification from the icon. Windows leaves it out during focus assist or full-screen
    /// apps (`NIIF_RESPECT_QUIET_TIME`).
    pub fn notify(&self, title: &str, body: &str) {
        self.texts.lock().unwrap().balloon = Some((title.to_owned(), body.to_owned()));
        self.refresh();
    }

    fn refresh(&self) {
        let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as _)), WM_REFRESH, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // The window closes, takes the icon away and ends the thread's message loop.
        let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A window that is never shown, only there for the icon's messages. Not a message-only
/// window: those do not get "TaskbarCreated".
unsafe fn create_window() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("soundpeats-pc-tray"),
            ..Default::default()
        };
        // Fails harmlessly when a tray made earlier in this process registered it already.
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

/// The app's icon from the exe (`build.rs`), at the size of small icons on this screen.
unsafe fn small_icon() -> HICON {
    unsafe {
        let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem());
        let from_exe = GetModuleHandleW(None)
            .and_then(|module| LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_DEFAULTCOLOR));
        match from_exe {
            Ok(icon) => HICON(icon.0),
            // An exe built without a resource compiler has no icon of its own.
            Err(_) => LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        }
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

/// Copies `text` into a fixed, zero-terminated field, cut to fit.
fn copy_text(field: &mut [u16], text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().take(field.len() - 1).collect();
    // Do not leave half of a surrogate pair at the end.
    if units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop();
    }
    field[..units.len()].copy_from_slice(&units);
    field[units.len()..].fill(0);
}

unsafe fn add_icon(hwnd: HWND) -> bool {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_TRAY;
    LOCAL.with_borrow(|local| {
        if let Some(local) = local {
            data.hIcon = local.icon;
            copy_text(&mut data.szTip, &local.texts.lock().unwrap().tip);
        }
    });
    unsafe {
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            return false;
        }
        // Version 4: a left click comes as NIN_SELECT, a right click as WM_CONTEXTMENU, and
        // both with the place to open a menu at.
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
    true
}

/// Shows the new tip and a waiting balloon.
unsafe fn refresh(hwnd: HWND) {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_TIP | NIF_SHOWTIP;
    LOCAL.with_borrow(|local| {
        let Some(local) = local else { return };
        let mut texts = local.texts.lock().unwrap();
        copy_text(&mut data.szTip, &texts.tip);
        if let Some((title, body)) = texts.balloon.take() {
            data.uFlags |= NIF_INFO;
            copy_text(&mut data.szInfoTitle, &title);
            copy_text(&mut data.szInfo, &body);
            // NIIF_USER: with the app's icon (hIcon) rather than an "information" sign.
            data.dwInfoFlags = NIIF_USER | NIIF_RESPECT_QUIET_TIME;
            data.uFlags |= NIF_ICON;
            data.hIcon = local.icon;
        }
    });
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

fn send(event: TrayEvent) {
    LOCAL.with_borrow(|local| {
        if let Some(local) = local {
            (local.on_event)(event);
        }
    });
}

/// The Windows menu of the icon, at `(x, y)` on the screen.
unsafe fn show_menu(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("開く"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("終了"));
        // Bold, as what a left click does.
        let _ = SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
        // Without this the menu stays open when the user clicks elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, hwnd, None);
        // Also from Microsoft's notes on TrackPopupMenu: lets the next menu work.
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match picked.0 as usize {
            MENU_OPEN => send(TrayEvent::Show),
            MENU_QUIT => send(TrayEvent::Quit),
            _ => {}
        }
    }
}

/// Lets Windows draw the menu dark when apps are set to dark. These are undocumented entries
/// of uxtheme.dll (by number: 135 `SetPreferredAppMode`, 136 `FlushMenuThemes`) that Windows
/// 10 1903 and later have; Explorer, Notepad++ and many tray apps use them. If they are
/// missing the menu is simply light.
unsafe fn allow_dark_menus() {
    unsafe {
        let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) else { return };
        if let Some(set_preferred_app_mode) = GetProcAddress(uxtheme, PCSTR(135 as _)) {
            let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_preferred_app_mode);
            // 1: AllowDark, follow the Windows setting.
            set_preferred_app_mode(1);
        }
        if let Some(flush_menu_themes) = GetProcAddress(uxtheme, PCSTR(136 as _)) {
            let flush_menu_themes: unsafe extern "system" fn() = std::mem::transmute(flush_menu_themes);
            flush_menu_themes();
        }
    }
}

unsafe fn run_messages() {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The low and high 16 bits as signed numbers (`GET_X_LPARAM`, `GET_Y_LPARAM`).
fn point_of(value: usize) -> (i32, i32) {
    (i32::from(value as u16 as i16), i32::from((value >> 16) as u16 as i16))
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                // Version 4: the event in the low word of lParam, the place in wParam.
                match lparam.0 as u32 & 0xFFFF {
                    event if [NIN_SELECT, NIN_KEYSELECT, NIN_BALLOONUSERCLICK].contains(&event) => send(TrayEvent::Show),
                    WM_CONTEXTMENU => {
                        let (mut x, mut y) = point_of(wparam.0);
                        if (x, y) == (0, 0) {
                            let mut p = POINT::default();
                            if GetCursorPos(&mut p).is_ok() {
                                (x, y) = (p.x, p.y);
                            }
                        }
                        show_menu(hwnd, x, y);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_REFRESH => {
                refresh(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => {
                let taskbar_created = LOCAL.with_borrow(|local| local.as_ref().map(|l| l.taskbar_created));
                if taskbar_created == Some(msg) && msg != 0 {
                    // Explorer started again (or crashed and came back): the icon is gone.
                    add_icon(hwnd);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_to_fit() {
        let mut field = [0xFFFFu16; 8];
        copy_text(&mut field, "SOUNDPEATS");
        assert_eq!(String::from_utf16_lossy(&field[..7]), "SOUNDPE");
        assert_eq!(field[7], 0);
        // A character outside the BMP is not cut in half.
        copy_text(&mut field, "abcdef🎧");
        assert_eq!(String::from_utf16_lossy(&field[..6]), "abcdef");
        assert_eq!(field[6], 0);
        let mut tip = [0u16; 128];
        copy_text(&mut tip, "short");
        assert_eq!(&tip[..6], &[b's' as u16, b'h' as u16, b'o' as u16, b'r' as u16, b't' as u16, 0]);
    }

    #[test]
    fn points_are_signed() {
        // A monitor left of the main one has negative coordinates.
        assert_eq!(point_of(0x0064_FFF6), (-10, 100));
    }
}
