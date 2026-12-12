//! Background thread that owns the connection to the earbuds. The GUI sends [`Command`]s and
//! receives [`Event`]s, so Bluetooth calls (some take seconds) never block drawing.
//!
//! The GUI shows a change as soon as it sends it. A state drawn up before the change arrived
//! here would make it jump back for a moment, so changes are counted on both sides and such a
//! state is dropped; the one that follows the change takes its place.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::driver::{Connector, Driver, Earbuds, Problem};
use crate::feature::Setting;
use crate::link::{LinkChoice, LinkKind};
use crate::model::Model;
use crate::report;
use crate::state::DeviceState;

/// The earbuds do not push battery levels, so they are polled.
const BATTERY_POLL: Duration = Duration::from_secs(60);
/// How long to listen for notifications between two looks at the commands.
const LISTEN: Duration = Duration::from_millis(100);
/// Attempts to connect again after the earbuds restarted.
const RESTART_ATTEMPTS: u32 = 8;

#[derive(Debug, Clone)]
pub enum Command {
    /// Without an address: the earbuds used last, or the ones connected to this PC.
    Connect { address: Option<u64>, link: LinkChoice },
    Disconnect,
    /// Read everything again.
    Refresh,
    /// Settings that restart the earbuds ([`Model::restarts_after`]) make the controller
    /// connect again afterwards.
    Set(Setting),
    /// Start (true) or stop the fit test.
    FitTest(bool),
    /// Ask for an [`Event::Report`].
    Report,
    Shutdown,
}

impl Command {
    /// Changes something the GUI shows at once, a setting or the earbuds themselves, so states
    /// from before are outdated. Always followed by a new state or by the end of the connection.
    fn is_change(&self) -> bool {
        matches!(self, Command::Set(_) | Command::FitTest(_) | Command::Connect { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Disconnected,
    Connecting,
    Connected(LinkKind),
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The earbuds paired with this PC, and which of them is meant by everything else.
    Earbuds { list: Vec<Earbuds>, current: usize },
    Model(Model),
    Connection(Connection),
    State(DeviceState),
    /// Something went wrong: a message for the user and, if known, the technical cause.
    Error { message: String, detail: Option<String> },
    /// Progress message that is not an error (e.g. waiting for the earbuds to restart).
    Notice(String),
    /// A text about the connected earbuds (see `report`).
    Report(String),
}

pub struct Controller {
    commands: Sender<Command>,
    /// Events, with the number of changes the thread had taken in by then.
    events: Receiver<(Event, u64)>,
    /// Changes sent so far.
    sent: Cell<u64>,
    done: Receiver<()>,
}

/// How long closing the app waits for the Bluetooth thread to release the link.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

impl Controller {
    /// `wake` is called after every event (the GUI passes `request_repaint`).
    pub fn spawn(connector: Box<dyn Connector>, wake: impl Fn() + Send + 'static) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || {
                let mut w = Worker {
                    connector,
                    commands: cmd_rx,
                    queue: VecDeque::new(),
                    taken: 0,
                    events: ev_tx,
                    wake: Box::new(wake),
                    earbuds: None,
                    driver: None,
                    shown: DeviceState::default(),
                    last_battery: Instant::now(),
                };
                w.run();
                // Drop the link here so the BLE session is released before the process exits;
                // otherwise Windows refuses a new GATT session for a few seconds.
                drop(w.driver.take());
                let _ = done_tx.send(());
            })
            .expect("spawn bluetooth thread");
        Controller { commands: cmd_tx, events: ev_rx, sent: Cell::new(0), done: done_rx }
    }

    pub fn send(&self, c: Command) {
        self.sent.set(self.sent.get() + u64::from(c.is_change()));
        let _ = self.commands.send(c);
    }

    /// The next event, if one comes within `wait`.
    pub fn event(&self, wait: Duration) -> Option<Event> {
        loop {
            let (event, taken) = self.events.recv_timeout(wait).ok()?;
            let outdated = matches!(event, Event::State(_)) && taken < self.sent.get();
            if !outdated {
                return Some(event);
            }
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        // The thread may be stuck in a slow Bluetooth call (e.g. connecting); do not wait forever.
        let _ = self.done.recv_timeout(SHUTDOWN_WAIT);
    }
}

/// The app is closing.
struct Closing;

struct Worker {
    connector: Box<dyn Connector>,
    commands: Receiver<Command>,
    /// Commands that arrived while another one was carried out.
    queue: VecDeque<Command>,
    /// Changes that arrived so far.
    taken: u64,
    events: Sender<(Event, u64)>,
    wake: Box<dyn Fn() + Send>,
    /// The earbuds in use, kept while disconnected.
    earbuds: Option<Earbuds>,
    driver: Option<Box<dyn Driver>>,
    /// The state the GUI has.
    shown: DeviceState,
    last_battery: Instant,
}

impl Worker {
    fn emit(&self, e: Event) {
        let _ = self.events.send((e, self.taken));
        (self.wake)();
    }

    /// Reports a problem; `cause` is only shown on request.
    fn fail(&self, message: &str, cause: Option<crate::Error>) {
        self.emit(Event::Error { message: message.into(), detail: cause.map(|e| e.to_string()) });
    }

    /// The next command, if one comes within `wait`.
    fn next(&mut self, wait: Duration) -> Result<Option<Command>, Closing> {
        if let Some(c) = self.queue.pop_front() {
            return Ok(Some(c));
        }
        match self.commands.recv_timeout(wait) {
            Ok(c) => {
                self.taken += u64::from(c.is_change());
                Ok(Some(c))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(Closing),
        }
    }

    fn run(&mut self) {
        loop {
            // Without a connection there is nothing to do but wait for commands.
            let wait = if self.driver.is_some() { Duration::ZERO } else { Duration::from_secs(3600) };
            match self.next(wait) {
                Ok(None) => {}
                Ok(Some(c)) => {
                    if let Err(Closing) = self.handle(c) {
                        return;
                    }
                }
                Err(Closing) => return,
            }
            // Notifications (touch controls, delayed answers to changes).
            self.with_driver(|d| d.listen(LISTEN));
            if self.driver.is_some() && self.last_battery.elapsed() >= BATTERY_POLL {
                self.with_driver(|d| d.read_battery().map(|()| None));
                self.last_battery = Instant::now();
            }
            self.show_changes();
        }
    }

    fn handle(&mut self, c: Command) -> Result<(), Closing> {
        match c {
            Command::Shutdown => return Err(Closing),
            Command::Connect { address, link } => self.connect(address, link),
            Command::Disconnect => {
                self.driver = None;
                self.emit(Event::Connection(Connection::Disconnected));
            }
            Command::Refresh => {
                self.with_driver(|d| d.read_all(&mut |_, _| {}).map(|()| None));
                self.show();
            }
            Command::Set(setting) => {
                if self.restarts(&setting) {
                    return self.set_and_reconnect(setting);
                }
                self.with_driver(|d| d.set(&setting));
                // Always report back: the GUI shows the new value already and must be corrected
                // when the earbuds refuse (e.g. noise cancelling while they sit in the case).
                self.show();
            }
            Command::FitTest(start) => {
                self.with_driver(|d| d.fit_test(start));
                self.show();
            }
            Command::Report => {
                let mut text = None;
                self.with_driver(|d| {
                    text = Some(report::write(d)?);
                    Ok(None)
                });
                if let Some(text) = text {
                    self.emit(Event::Report(text));
                }
            }
        }
        Ok(())
    }

    /// Runs something on the connected earbuds; nothing happens without any. If the link is
    /// gone, so is the driver afterwards.
    fn with_driver(&mut self, f: impl FnOnce(&mut dyn Driver) -> crate::Result<Option<Problem>>) {
        let Some(driver) = self.driver.as_mut() else { return };
        match f(driver.as_mut()) {
            Ok(None) => {}
            Ok(Some(Problem::Eq)) => self.fail("イコライザーを変更できませんでした", None),
            Ok(Some(Problem::FitTest)) => self.fail("フィット感検出を始められませんでした", None),
            Ok(Some(Problem::NoFitResult)) => self.fail("フィット感を測定できませんでした", None),
            Err(e) => {
                self.show_changes();
                self.driver = None;
                self.fail("イヤホンとの接続が切れました", Some(e));
                self.emit(Event::Connection(Connection::Disconnected));
            }
        }
    }

    /// Whether the earbuds restart after this change.
    fn restarts(&self, setting: &Setting) -> bool {
        let Setting::Switch(s, _) = *setting else { return false };
        self.driver.as_ref().is_some_and(|d| d.model().restarts_after(s))
    }

    /// Sends the state to the GUI. Changes still waiting in line count as done: the GUI shows
    /// them already.
    fn show(&mut self) {
        for c in self.commands.try_iter() {
            self.taken += u64::from(c.is_change());
            self.queue.push_back(c);
        }
        if let Some(driver) = &self.driver {
            self.shown = driver.state().clone();
            let mut state = self.shown.clone();
            for c in &self.queue {
                match c {
                    Command::Set(setting) if !self.restarts(setting) => state.expect(setting),
                    Command::FitTest(on) => state.fit_testing = *on,
                    _ => {}
                }
            }
            self.emit(Event::State(state));
        }
    }

    fn show_changes(&mut self) {
        if self.driver.as_ref().is_some_and(|d| *d.state() != self.shown) {
            self.show();
        }
    }

    // --- Connecting -------------------------------------------------------------------------

    fn connect(&mut self, address: Option<u64>, link: LinkChoice) {
        self.driver = None;
        self.emit(Event::Connection(Connection::Connecting));
        if let Err((message, cause)) = self.find(address) {
            self.fail(message, cause);
            self.emit(Event::Connection(Connection::Disconnected));
        } else if let Err(e) = self.try_connect(link) {
            self.fail("イヤホンに接続できませんでした。ケースから出して、もう一度接続してください", Some(e));
            self.emit(Event::Connection(Connection::Disconnected));
        }
    }

    /// Looks up the paired earbuds and picks the ones to use: those at `address`, else the
    /// ones used last, else the ones connected to this PC.
    fn find(&mut self, address: Option<u64>) -> Result<(), (&'static str, Option<crate::Error>)> {
        let list = match self.connector.earbuds() {
            Ok(list) => list,
            Err(e) if e.is_bluetooth_off() => {
                return Err(("Bluetooth がオフになっています。Windows の設定でオンにしてください", Some(e)));
            }
            Err(e) => return Err(("Bluetooth を使えませんでした", Some(e))),
        };
        let wanted = address.or(self.earbuds.as_ref().map(|e| e.address));
        let current = list.iter().position(|e| Some(e.address) == wanted).unwrap_or(0);
        let Some(earbuds) = list.get(current).cloned() else {
            return Err(("イヤホンが見つかりません。Windows の Bluetooth 設定でペアリングしてください", None));
        };
        self.emit(Event::Model(Model::from_name(&earbuds.name)));
        self.emit(Event::Earbuds { list, current });
        self.earbuds = Some(earbuds);
        Ok(())
    }

    fn try_connect(&mut self, link: LinkChoice) -> crate::Result<()> {
        let Some(earbuds) = &self.earbuds else { return crate::err("no earbuds to connect to") };
        let mut driver = self.connector.open(earbuds, link)?;
        // Connected once the GUI has something to show; the rest follows a moment later.
        let kind = driver.link();
        driver.read_all(&mut |model, state| {
            self.emit(Event::Model(model.clone()));
            self.emit(Event::State(state.clone()));
            self.emit(Event::Connection(Connection::Connected(kind)));
        })?;
        self.driver = Some(driver);
        self.last_battery = Instant::now();
        self.show();
        Ok(())
    }

    /// For settings that restart the earbuds: send, let go of the link, then connect again
    /// once the earbuds are back.
    fn set_and_reconnect(&mut self, setting: Setting) -> Result<(), Closing> {
        let Some(mut driver) = self.driver.take() else { return Ok(()) };
        // Sending can take several seconds (the earbuds restart before they acknowledge it), so
        // tell the GUI right away.
        self.emit(Event::Notice("イヤホンを再起動しています…".into()));
        self.emit(Event::Connection(Connection::Connecting));
        // The link may break while sending. What came of it is read after the restart.
        let _ = driver.set(&setting);
        let link = LinkChoice::Only(driver.link());
        drop(driver);
        let (mut wait, between) = self.connector.restart_waits();
        for attempt in 1..=RESTART_ATTEMPTS {
            // Commands other than Shutdown are dropped: the GUI disables its controls meanwhile.
            let until = Instant::now() + wait;
            while let Some(c) = self.next(until.saturating_duration_since(Instant::now()))? {
                if matches!(c, Command::Shutdown) {
                    return Err(Closing);
                }
            }
            wait = between;
            match self.try_connect(link) {
                Ok(()) => break,
                Err(_) if attempt < RESTART_ATTEMPTS => {}
                Err(e) => {
                    self.fail("イヤホンに再接続できませんでした", Some(e));
                    self.emit(Event::Connection(Connection::Disconnected));
                }
            }
        }
        self.emit(Event::Notice(String::new()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature::Switch;

    #[test]
    fn outdated_states_are_dropped() {
        let (commands, _arrived) = mpsc::channel();
        let (thread, events) = mpsc::channel();
        let ctl = Controller { commands, events, sent: Cell::new(0), done: mpsc::channel().1 };
        let state = |fit_test| {
            let mut s = DeviceState::default();
            s.fit_test = fit_test;
            Event::State(s)
        };
        let next = || ctl.event(Duration::ZERO);

        thread.send((state(false), 0)).unwrap();
        assert!(matches!(next(), Some(Event::State(_))));

        // Drawn up while the change was on its way.
        ctl.send(Command::Set(Setting::Switch(Switch::GameMode, true)));
        thread.send((state(false), 0)).unwrap();
        thread.send((Event::Notice("shown anyway".into()), 0)).unwrap();
        thread.send((state(true), 1)).unwrap();
        assert!(matches!(next(), Some(Event::Notice(_))));
        assert!(matches!(next(), Some(Event::State(s)) if s.fit_test));
        assert!(next().is_none());

        // Commands that change nothing do not count.
        ctl.send(Command::Refresh);
        thread.send((state(false), 1)).unwrap();
        assert!(next().is_some());
    }
}
