//! Staying in the tray: closing the window hides it, and the app goes on running (and stays
//! connected to the earbuds) until "終了" in the tray's menu.
//!
//! Modelled on factorio-launcher (github.com/nanaios/factorio-launcher), which does the same:
//! * The tray icon's menu is drawn by the app (`tray_menu.rs`).
//! * On by default; "閉じてもトレイに常駐" on the 情報 page turns it off, at once, with the
//!   tray icon.
//! * The first time the window hides, a notification says where the app went.
//! * A request to close the window while it is hidden does not come from the user but from
//!   another program (Windows' Restart Manager, `taskkill`, an installer): the app ends.
//! * Without a tray icon the app ends on close, so it never hides without a way back.
//! * Starting the app again shows the window of the running one (`instance.rs`).
//!
//! While hidden, eframe calls `App::logic` but not `App::ui`, so everything that must go on
//! while nobody looks (the earbuds' events, updates, the tray) is handled in `logic`.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, ViewportCommand};
use peats::controller::Connection;

use super::prefs::Prefs;
use crate::App;

/// What comes from outside the window: the tray, or a copy of the app started again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Show,
    Quit,
    /// Open the tray menu at this point, in pixels on the screen.
    Menu { x: i32, y: i32 },
}

pub struct Resident {
    prefs: Prefs,
    /// Where `prefs` are saved; `None` when they are not (tests, no `%APPDATA%`).
    prefs_path: Option<PathBuf>,
    sender: Sender<Signal>,
    signals: Receiver<Signal>,
    #[cfg(windows)]
    tray: Option<super::tray::Tray>,
    /// The window is hidden in the tray.
    hidden: bool,
    /// Ending for real: a close is not turned into hiding.
    quitting: bool,
}

impl Resident {
    /// No tray and nothing saved: for tests and screenshots.
    pub fn off() -> Resident {
        let (sender, signals) = mpsc::channel();
        Resident {
            prefs: Prefs { resident: false, ..Prefs::default() },
            prefs_path: None,
            sender,
            signals,
            #[cfg(windows)]
            tray: None,
            hidden: false,
            quitting: false,
        }
    }

    /// The saved settings, and the tray if they ask for it.
    pub fn start(ctx: &egui::Context) -> Resident {
        let mut resident = Resident::off();
        resident.prefs_path = Prefs::path();
        resident.prefs = resident.prefs_path.as_deref().map(Prefs::load).unwrap_or_default();
        resident.apply(ctx);
        // SOUNDPEATS_TRAY_MENU=x,y: open the tray menu there (pixels) a moment after starting,
        // to look at it without clicking the icon.
        let at = std::env::var("SOUNDPEATS_TRAY_MENU").ok().and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
        });
        if let Some((x, y)) = at {
            let send = resident.sender(ctx);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                send(Signal::Menu { x, y });
            });
        }
        resident
    }

    /// Sends signals into the app and wakes it, even while the window is hidden.
    pub fn sender(&self, ctx: &egui::Context) -> impl Fn(Signal) + Send + Clone + 'static {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        move |signal| {
            let _ = sender.send(signal);
            ctx.request_repaint();
        }
    }

    pub fn enabled(&self) -> bool {
        self.prefs.resident
    }

    /// Shows or takes away the tray icon to match the setting.
    fn apply(&mut self, ctx: &egui::Context) {
        #[cfg(windows)]
        {
            use super::tray::{Tray, TrayEvent};
            if !self.prefs.resident {
                self.tray = None;
            } else if self.tray.is_none() {
                let send = self.sender(ctx);
                self.tray = Tray::new(peats::APP_NAME, move |event| {
                    send(match event {
                        TrayEvent::Show => Signal::Show,
                        TrayEvent::Menu { x, y } => Signal::Menu { x, y },
                    })
                });
            }
        }
        #[cfg(not(windows))]
        let _ = ctx;
    }

    /// There is an icon to bring the window back with.
    fn has_tray(&self) -> bool {
        #[cfg(windows)]
        return self.tray.is_some();
        #[cfg(not(windows))]
        false
    }

    fn save(&self) {
        if let Some(path) = &self.prefs_path {
            // Not saved: the setting holds until the app ends. Nothing to show for it.
            let _ = self.prefs.save(path);
        }
    }

    fn set_tip(&self, _tip: &str) {
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            tray.set_tip(_tip);
        }
    }

    fn notify(&self, _title: &str, _body: &str) {
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            tray.notify(_title, _body);
        }
    }
}

impl App {
    /// What goes on whether the window is shown or not. Called by eframe before every frame,
    /// and alone while the window is hidden.
    pub(crate) fn background(&mut self, ctx: &egui::Context) {
        self.poll_events(ctx);
        if self.updater.poll() {
            // The installer replaces the exe and starts the app again.
            self.quit(ctx);
        }
        while let Ok(signal) = self.resident.signals.try_recv() {
            match signal {
                Signal::Show => self.show_window(ctx),
                Signal::Quit => self.quit(ctx),
                Signal::Menu { x, y } => self.open_tray_menu(ctx, x, y),
            }
        }
        self.hide_on_close(ctx);
        let tip = self.tray_tip();
        self.resident.set_tip(&tip);
    }

    /// "閉じてもトレイに常駐" on the 情報 page.
    pub(crate) fn set_resident(&mut self, ctx: &egui::Context, on: bool) {
        self.resident.prefs.resident = on;
        self.resident.save();
        self.resident.apply(ctx);
    }

    /// Brings the window back, also when minimized, in front of the others.
    pub(crate) fn show_window(&mut self, ctx: &egui::Context) {
        self.resident.hidden = false;
        for command in [ViewportCommand::Visible(true), ViewportCommand::Minimized(false), ViewportCommand::Focus] {
            ctx.send_viewport_cmd(command);
        }
    }

    /// Ends the app, also when it would stay in the tray.
    pub(crate) fn quit(&mut self, ctx: &egui::Context) {
        self.resident.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
        // The command takes effect in the next pass.
        ctx.request_repaint();
    }

    /// Hides the window instead of letting it close.
    fn hide_on_close(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        let r = &mut self.resident;
        // Hidden: whoever closes the window now is not the user.
        if !closing || !r.prefs.resident || !r.has_tray() || r.quitting || r.hidden {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        r.hidden = true;
        if !r.prefs.told_resident {
            // Told once; after that the menu is what the user needs, so it says where it is.
            r.notify(
                "トレイで動いています",
                "ウィンドウを閉じても終了しません。トレイのアイコンから開けます。終了するときは、アイコンを右クリックして「終了」を選んでください。",
            );
            r.prefs.told_resident = true;
            r.save();
        }
    }

    /// Text shown when the pointer rests on the tray icon: the app, the earbuds and their
    /// charge.
    pub(crate) fn tray_tip(&self) -> String {
        let status = match self.conn {
            Connection::Connected(_) => {
                let b = &self.state.battery;
                let parts: Vec<String> = [("左", b.left), ("右", b.right), ("ケース", b.case)]
                    .into_iter()
                    .filter_map(|(name, level)| Some(format!("{name} {}%", level?)))
                    .collect();
                if parts.is_empty() { self.name() } else { format!("{}  {}", self.name(), parts.join("・")) }
            }
            Connection::Connecting => "接続しています…".into(),
            Connection::Disconnected => "未接続".into(),
        };
        format!("{}\n{status}", peats::APP_NAME)
    }
}
