//! Only one copy of the app runs at a time.
//!
//! The app stays in the tray when its window is closed, so starting it again from the Start
//! menu would otherwise make a second copy, and two copies would fight over the earbuds. The
//! first copy holds a named mutex and waits on two named events; a later copy sets "show" and
//! goes away, and `--quit` (used by the installer) sets "quit" and waits for the mutex to be
//! let go, which happens when the first copy's process ends.
//!
//! Debug builds use other names, so `cargo run` works next to the installed app.

use std::thread;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, OpenEventW, OpenMutexW, EVENT_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
    WaitForMultipleObjects, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::HSTRING;

/// How long `--quit` waits for the running copy to end.
const QUIT_TIMEOUT_MS: u32 = 10_000;

/// What a later copy asks of the running one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Bring the window back.
    Show,
    /// End, even when staying in the tray.
    Quit,
}

/// `Local\` keeps the names to this Windows session: another user signed in at the same time
/// runs a copy of their own.
fn name(what: &str) -> HSTRING {
    let build = if cfg!(debug_assertions) { "-dev" } else { "" };
    HSTRING::from(format!("Local\\soundpeats-pc{build}-{what}"))
}

/// Marks the first copy. Kept for as long as the app runs: the mutex in it is let go when the
/// process ends.
pub struct FirstInstance {
    _running: Handle,
    show: Handle,
    quit: Handle,
}

/// A handle closed on drop. Raw handles are not `Send`; the number is.
struct Handle(isize);

impl Handle {
    fn get(&self) -> HANDLE {
        HANDLE(self.0 as _)
    }
}

impl From<HANDLE> for Handle {
    fn from(h: HANDLE) -> Self {
        Handle(h.0 as isize)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.get()) };
    }
}

/// The first copy gets `Some`. A later one asks the first to show its window and gets `None`.
/// When the names cannot be made at all, the app runs anyway (`Some` of nothing to listen to
/// is not worth the trouble: two copies are better than none).
pub fn claim_or_show() -> Option<Option<FirstInstance>> {
    unsafe {
        // Made by whichever copy comes first; later ones open the same events.
        let (Ok(show), Ok(quit)) = (CreateEventW(None, false, false, &name("show")), CreateEventW(None, false, false, &name("quit")))
        else {
            return Some(None);
        };
        let (show, quit) = (Handle::from(show), Handle::from(quit));
        let Ok(running) = CreateMutexW(None, true, &name("running")) else { return Some(None) };
        let running = Handle::from(running);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // The running copy may bring its window to the front: this one was just started
            // by the user, so it is allowed to and can pass that on.
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(show.get());
            return None;
        }
        Some(Some(FirstInstance { _running: running, show, quit }))
    }
}

impl FirstInstance {
    /// Waits for requests on a thread of its own, for as long as the app runs.
    pub fn listen(self, on_request: impl Fn(Request) + Send + 'static) {
        let spawned = thread::Builder::new().name("instance".into()).spawn(move || {
            // The whole of `self`: a closure that named only the events would take only them
            // (edition 2021 captures fields), and the mutex would be closed right away, so a
            // later copy would see none running.
            let first = self;
            let handles = [first.show.get(), first.quit.get()];
            loop {
                let woke = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                match woke.0.wrapping_sub(WAIT_OBJECT_0.0) {
                    0 => on_request(Request::Show),
                    1 => on_request(Request::Quit),
                    _ => return,
                }
            }
        });
        // Without the thread a later copy only fails to bring the window back.
        drop(spawned);
    }
}

/// Ends the running copy, if any, and waits until it is gone. False if it is still running
/// after a while (it may be stuck, or belong to an administrator).
pub fn quit_running() -> bool {
    unsafe {
        let Ok(running) = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name("running")) else {
            return true; // not running
        };
        let running = Handle::from(running);
        let Ok(quit) = OpenEventW(EVENT_MODIFY_STATE, false, &name("quit")) else { return false };
        let quit = Handle::from(quit);
        if SetEvent(quit.get()).is_err() {
            return false;
        }
        let woke = WaitForSingleObject(running.get(), QUIT_TIMEOUT_MS);
        woke == WAIT_OBJECT_0 || woke == WAIT_ABANDONED
    }
}
