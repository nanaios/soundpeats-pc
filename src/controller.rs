//! Background thread that owns the Bluetooth connection. The GUI sends [`Command`]s and
//! receives [`Event`]s, so WinRT calls (some take seconds) never block drawing.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use crate::device::{DEFAULT_TIMEOUT, Device};
use crate::proto::{Frame, NoiseControl, cmd, qtil};
use crate::state::{BATTERY_QUERIES, DeviceState, EQ_QUERIES, STATE_QUERIES};
use crate::transport::LinkKind;

/// The earbuds do not push battery levels, so they are polled.
const BATTERY_POLL: Duration = Duration::from_secs(60);
/// How long to listen after a setter before reading the value back.
const SETTLE: Duration = Duration::from_millis(400);

/// After a setting that reboots the earbuds: first reconnect attempt, then the pause between
/// attempts. The app waits for the device in a similar way ("Waiting for device to reconnect").
const RESTART_FIRST_WAIT: Duration = Duration::from_secs(6);
const RESTART_RETRY_WAIT: Duration = Duration::from_secs(4);
const RESTART_ATTEMPTS: u32 = 8;

/// Fit test: the result counts once no newer one came for this long; give up when nothing
/// came at all.
const FIT_SETTLE: Duration = Duration::from_secs(1);
const FIT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub enum Command {
    Connect(LinkKind),
    Disconnect,
    Refresh,
    SetNoiseControl(NoiseControl),
    SetAncScene(u8),
    SetTransparencyScene(u8),
    SetGameMode(bool),
    SetWearDetection(bool),
    SetTouchDisabled(bool),
    /// `(gesture, action)`, see `proto::gesture_name` / `proto::action_name`.
    SetKeyMapping(u8, u8),
    SetLeAudio(bool),
    /// Reboots the earbuds; the controller reconnects afterwards.
    SetMultipoint(bool),
    /// Reboots the earbuds and turns multipoint off; the controller reconnects afterwards.
    SetLdac(bool),
    SetDolby(bool),
    /// Prompt tone volume, 0–100.
    SetPromptVolume(u8),
    /// `proto::VOICE_LANGUAGES` code.
    SetVoiceLanguage(u8),
    SetDrainage(bool),
    /// Find the earbuds: make the left or right one ring, or stop it.
    SetRing { left: bool, on: bool },
    /// Qualcomm EQ preset (`qtil::PRESET_OFF`, `qtil::PRESET_USER` or a numbered preset).
    SetEqPreset(u8),
    /// One band of the Qualcomm user EQ: `(band index, gain in dB)`.
    SetEqGain(u8, f32),
    /// Start (true) or stop the fit test. Results arrive as notifications; the controller
    /// stops the test by itself once they settle.
    FitTest(bool),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Disconnected,
    Connecting(LinkKind),
    Connected(LinkKind),
}

#[derive(Debug, Clone)]
pub enum Event {
    Connection(Connection),
    State(DeviceState),
    Error(String),
    /// Progress message that is not an error (e.g. waiting for the earbuds to reboot).
    Notice(String),
    /// Bluetooth address of the earbuds, once the paired device was found.
    Address(u64),
}

pub struct Controller {
    commands: Sender<Command>,
    pub events: Receiver<Event>,
    done: Receiver<()>,
}

/// How long closing the app waits for the Bluetooth thread to release the link.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

impl Controller {
    /// `wake` is called after every event (the GUI passes `request_repaint`). Without an
    /// `address`, the first paired Air6 Pro is looked up when connecting.
    pub fn spawn(address: Option<u64>, wake: impl Fn() + Send + 'static) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || {
                let mut w = Worker {
                    address,
                    commands: cmd_rx,
                    events: ev_tx,
                    wake: Box::new(wake),
                    dev: None,
                    kind: LinkKind::Ble,
                    state: DeviceState::default(),
                    fit_started: None,
                    fit_result_at: None,
                };
                w.run();
                // Drop the link here so the BLE session is released before the process exits;
                // otherwise Windows refuses a new GATT session for a few seconds.
                drop(w.dev.take());
                let _ = done_tx.send(());
            })
            .expect("spawn bluetooth thread");
        Controller { commands: cmd_tx, events: ev_rx, done: done_rx }
    }

    pub fn send(&self, c: Command) {
        let _ = self.commands.send(c);
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        // The thread may be stuck in a slow WinRT call (e.g. connecting); do not wait forever.
        let _ = self.done.recv_timeout(SHUTDOWN_WAIT);
    }
}

struct Worker {
    /// Earbuds to connect to; `None` until the paired device was found.
    address: Option<u64>,
    commands: Receiver<Command>,
    events: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
    dev: Option<Device>,
    /// Link of the current (or last) connection, reused when reconnecting after a reboot.
    kind: LinkKind,
    state: DeviceState,
    fit_started: Option<Instant>,
    /// When the last fit test result arrived.
    fit_result_at: Option<Instant>,
}

impl Worker {
    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
        (self.wake)();
    }

    fn run(&mut self) {
        let mut last_battery = Instant::now();
        loop {
            let next = if self.dev.is_some() {
                match self.commands.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match self.commands.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            };

            if let Some(c) = next {
                match c {
                    Command::Shutdown => return,
                    Command::Connect(kind) => {
                        self.connect(kind);
                        last_battery = Instant::now();
                    }
                    Command::Disconnect => self.drop_link(None),
                    Command::Refresh => {
                        self.query_all(STATE_QUERIES);
                        self.query_eq();
                        if self.dev.is_some() {
                            self.emit(Event::State(self.state.clone()));
                        }
                    }
                    Command::SetNoiseControl(m) => {
                        self.set(cmd::SET_NOISE_CANCELLATION_MODE, m as u8, cmd::GET_NOISE_CANCELLATION_MODE)
                    }
                    Command::SetAncScene(id) => {
                        self.set(cmd::SET_NOISE_CANCELLATION_SCENE, id, cmd::GET_NOISE_CANCELLATION_SCENE)
                    }
                    Command::SetTransparencyScene(id) => {
                        self.set(cmd::SET_TRANSPARENCY_SCENE_MODE, id, cmd::GET_TRANSPARENCY_SCENE_MODE)
                    }
                    Command::SetGameMode(on) => self.set(cmd::SET_GAME_MODE, on as u8, cmd::GET_GAME_MODE_STATUS),
                    Command::SetWearDetection(on) => {
                        self.set(cmd::SET_IN_EAR_DETECTION, on as u8, cmd::GET_IN_EAR_DETECTION_STATUS)
                    }
                    Command::SetTouchDisabled(on) => {
                        self.set(cmd::SET_TOUCH_DISABLE, on as u8, cmd::GET_TOUCH_DISABLE_STATUS)
                    }
                    Command::SetKeyMapping(gesture, action) => self.set_bytes(
                        cmd::SET_CUSTOM_OPERATION_MAPPING,
                        &[gesture, action],
                        cmd::GET_CUSTOM_OPERATION_MAPPING,
                    ),
                    Command::SetLeAudio(on) => self.set(cmd::SET_LE_AUDIO, on as u8, cmd::GET_LE_AUDIO_STATUS),
                    Command::SetMultipoint(on) => {
                        if self.set_and_wait_for_reboot(cmd::SET_1TO2, on as u8) {
                            return;
                        }
                        last_battery = Instant::now();
                    }
                    Command::SetLdac(on) => {
                        if self.set_and_wait_for_reboot(cmd::SET_LDAC, on as u8) {
                            return;
                        }
                        last_battery = Instant::now();
                    }
                    Command::SetDolby(on) => self.set(cmd::SET_DOLBY_EFFECT, on as u8, cmd::GET_DOLBY_EFFECT_STATUS),
                    Command::SetPromptVolume(v) => self.set(cmd::SET_PROMPT_VOLUME, v.min(100), cmd::GET_PROMPT_VOLUME),
                    Command::SetVoiceLanguage(code) => self.set(cmd::SET_VOICE_LANGUAGE, code, cmd::GET_VOICE_LANGUAGE),
                    Command::SetDrainage(on) => self.set(cmd::SET_WATER_DRAINAGE, on as u8, cmd::GET_WATER_DRAINAGE_STATUS),
                    Command::SetRing { left: true, on } => {
                        self.set(cmd::SET_LEFT_EAR_RING, on as u8, cmd::GET_LEFT_EAR_RING_STATUS)
                    }
                    Command::SetRing { left: false, on } => {
                        self.set(cmd::SET_RIGHT_EAR_RING, on as u8, cmd::GET_RIGHT_EAR_RING_STATUS)
                    }
                    Command::SetEqPreset(id) => self.set_eq_preset(id),
                    Command::SetEqGain(band, db) => self.set_eq_gain(band, db),
                    Command::FitTest(true) => self.start_fit_test(),
                    Command::FitTest(false) => self.stop_fit_test(None),
                }
            }

            let Some(dev) = self.dev.as_mut() else { continue };
            // Notifications (touch controls, delayed answers to setters).
            let frames = dev.listen(Duration::from_millis(100));
            let closed = dev.is_closed();
            self.apply(&frames);
            if closed {
                self.drop_link(Some("イヤホンとの接続が切れました".into()));
            } else if last_battery.elapsed() >= BATTERY_POLL {
                self.query_all(BATTERY_QUERIES);
                last_battery = Instant::now();
            } else {
                self.check_fit_test();
            }
        }
    }

    fn connect(&mut self, kind: LinkKind) {
        self.dev = None;
        self.kind = kind;
        self.state = DeviceState::default();
        self.emit(Event::Connection(Connection::Connecting(kind)));
        if self.address.is_none() {
            let error = match crate::transport::find_paired() {
                Ok(Some(address)) => {
                    self.address = Some(address);
                    self.emit(Event::Address(address));
                    None
                }
                Ok(None) => Some(
                    "ペアリング済みの SOUNDPEATS Air6 Pro が見つかりません。Windows の Bluetooth 設定でペアリングしてから、もう一度接続してください。"
                        .to_string(),
                ),
                Err(e) => Some(format!("ペアリング済みのイヤホンを探せませんでした: {e}")),
            };
            if let Some(e) = error {
                self.emit(Event::Error(e));
                self.emit(Event::Connection(Connection::Disconnected));
                return;
            }
        }
        if let Err(e) = self.try_connect() {
            self.emit(Event::Error(format!("接続できませんでした: {e}")));
            self.emit(Event::Connection(Connection::Disconnected));
        }
    }

    fn try_connect(&mut self) -> crate::Result<()> {
        let Some(address) = self.address else {
            return crate::err("no earbuds to connect to");
        };
        let mut d = Device::connect(address, self.kind)?;
        // PEATS_TRACE=1: print every chunk sent and received (debugging).
        if std::env::var_os("PEATS_TRACE").is_some() {
            let t0 = Instant::now();
            d.trace = Some(Box::new(move |dir, b| eprintln!("[{:7.3}] {dir} {}", t0.elapsed().as_secs_f32(), crate::proto::hex(b))));
        }
        self.dev = Some(d);
        self.emit(Event::Connection(Connection::Connected(self.kind)));
        self.query_all(STATE_QUERIES);
        self.query_eq();
        self.emit(Event::State(self.state.clone()));
        Ok(())
    }

    /// For settings that reboot the earbuds (LDAC, multipoint): send, let go of the link,
    /// then reconnect once the earbuds are back. Returns true if shutdown was requested meanwhile.
    fn set_and_wait_for_reboot(&mut self, id: u16, value: u8) -> bool {
        // The write itself can take several seconds (the earbuds start rebooting before they
        // acknowledge it), so tell the GUI right away.
        self.emit(Event::Notice("設定を送っています。イヤホンが再起動します…".into()));
        if !self.exchange(id, &[value], SETTLE) {
            self.emit(Event::Notice(String::new()));
            return false;
        }
        self.dev = None;
        self.state = DeviceState::default();
        self.emit(Event::State(self.state.clone()));
        self.emit(Event::Connection(Connection::Connecting(self.kind)));
        self.emit(Event::Notice("イヤホンが再起動しています。再接続を待っています…".into()));
        let mut wait = RESTART_FIRST_WAIT;
        for attempt in 1..=RESTART_ATTEMPTS {
            // Commands other than Shutdown are dropped: the GUI disables its controls meanwhile.
            if let Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) = self.commands.recv_timeout(wait) {
                return true;
            }
            wait = RESTART_RETRY_WAIT;
            match self.try_connect() {
                Ok(()) => {
                    self.emit(Event::Notice(String::new()));
                    return false;
                }
                Err(_) if attempt < RESTART_ATTEMPTS => {}
                Err(e) => {
                    self.emit(Event::Notice(String::new()));
                    self.emit(Event::Error(format!("再起動後に再接続できませんでした: {e}")));
                    self.emit(Event::Connection(Connection::Disconnected));
                }
            }
        }
        false
    }

    fn drop_link(&mut self, reason: Option<String>) {
        if self.dev.take().is_some() || reason.is_some() {
            if let Some(r) = reason {
                self.emit(Event::Error(r));
            }
            self.emit(Event::Connection(Connection::Disconnected));
        }
    }

    fn apply(&mut self, frames: &[Frame]) {
        let mut changed = false;
        for f in frames {
            let fit_result = qtil::split(f) == Some((qtil::FEATURE_EARBUD_FIT, qtil::TYPE_NOTIFICATION, qtil::FIT_NOTIFY_RESULT));
            if fit_result && self.state.fit_testing {
                self.fit_result_at = Some(Instant::now());
            }
            changed |= self.state.apply(f);
        }
        if changed {
            self.emit(Event::State(self.state.clone()));
        }
    }

    /// Runs one request on the device; applies its answer and anything else that arrived
    /// meanwhile. `None` when there is no link or it failed (it is dropped then), otherwise the
    /// answer, if one came in time.
    fn call(&mut self, request: impl FnOnce(&mut Device) -> crate::Result<Option<Frame>>) -> Option<Option<Frame>> {
        let dev = self.dev.as_mut()?;
        let result = request(dev);
        let mut frames = std::mem::take(&mut dev.unsolicited);
        let closed = dev.is_closed();
        match result {
            Ok(answer) => {
                frames.extend(answer.clone());
                self.apply(&frames);
                if closed {
                    self.drop_link(Some("イヤホンとの接続が切れました".into()));
                    return None;
                }
                Some(answer)
            }
            Err(e) => {
                self.apply(&frames);
                self.drop_link(Some(format!("送信できませんでした: {e}")));
                None
            }
        }
    }

    /// Sends one vendor 0x000A request; false if the link is gone.
    fn exchange(&mut self, id: u16, payload: &[u8], timeout: Duration) -> bool {
        self.call(|d| d.request(id, payload, timeout)).is_some()
    }

    /// Sends one Qualcomm GAIA v3 command (see [`Device::request_qtil`]).
    fn qtil(&mut self, feature: u8, id: u8, payload: &[u8]) -> Option<Option<Frame>> {
        self.call(|d| d.request_qtil(feature, id, payload, DEFAULT_TIMEOUT))
    }

    /// Reads the Qualcomm EQ. Stops quietly if the earbuds do not have it.
    fn query_eq(&mut self) {
        for &id in EQ_QUERIES {
            let answer = match self.qtil(qtil::FEATURE_MUSIC_PROCESSING, id, &[]) {
                None => return,
                Some(Some(f)) if !qtil::is_error(&f) => f,
                Some(_) => return,
            };
            if id == qtil::EQ_GET_USER_BAND_COUNT
                && let Some(&n @ 1..) = answer.payload.first()
            {
                self.qtil(qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_USER_BANDS, &[0, n - 1]);
            }
        }
    }

    /// Listens for `d`, applying whatever arrives; false if the link is gone.
    fn settle(&mut self, d: Duration) -> bool {
        self.call(|dev| {
            let frames = dev.listen(d);
            dev.unsolicited.extend(frames);
            Ok(None)
        })
        .is_some()
    }

    // The earbuds answer EQ writes at once but apply them ~0.2 s later (a read right after the
    // answer still shows the old value), so wait before reading back.

    fn set_eq_preset(&mut self, id: u8) {
        if let Some(answer) = self.qtil(qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_SELECT, &[id]) {
            if answer.as_ref().is_none_or(qtil::is_error) {
                self.emit(Event::Error("イコライザーを切り替えられませんでした".into()));
            }
            if self.settle(SETTLE) {
                self.qtil(qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_SELECTED, &[]);
            }
        }
        if self.dev.is_some() {
            self.emit(Event::State(self.state.clone()));
        }
    }

    fn set_eq_gain(&mut self, band: u8, db: f32) {
        let payload = qtil::user_gain_payload(band, db);
        if let Some(answer) = self.qtil(qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_SET_USER_GAINS, &payload) {
            if answer.as_ref().is_none_or(qtil::is_error) {
                self.emit(Event::Error("イコライザーのゲインを変更できませんでした".into()));
            }
            if self.settle(SETTLE) {
                self.qtil(qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_USER_BANDS, &[band, band]);
            }
        }
        if self.dev.is_some() {
            self.emit(Event::State(self.state.clone()));
        }
    }

    fn start_fit_test(&mut self) {
        if self.state.fit_testing {
            return;
        }
        // GAIA v3 notifications only arrive for features that were registered (Qualcomm's
        // library registers every feature when it connects; we only need this one).
        if self.qtil(qtil::FEATURE_BASIC, qtil::BASIC_REGISTER_NOTIFICATION, &[qtil::FEATURE_EARBUD_FIT]).is_none() {
            return;
        }
        self.state.fit = None;
        match self.qtil(qtil::FEATURE_EARBUD_FIT, qtil::FIT_SET_TEST, &[1]) {
            None => return,
            Some(Some(f)) if !qtil::is_error(&f) => {
                self.state.fit_testing = true;
                self.fit_started = Some(Instant::now());
                self.fit_result_at = None;
            }
            Some(_) => self.emit(Event::Error("フィット感検出を始められませんでした".into())),
        }
        self.emit(Event::State(self.state.clone()));
    }

    fn stop_fit_test(&mut self, error: Option<String>) {
        self.state.fit_testing = false;
        self.fit_started = None;
        self.fit_result_at = None;
        self.qtil(qtil::FEATURE_EARBUD_FIT, qtil::FIT_SET_TEST, &[0]);
        if let Some(e) = error {
            self.emit(Event::Error(e));
        }
        if self.dev.is_some() {
            self.emit(Event::State(self.state.clone()));
        }
    }

    /// Take the result once no new one came for [`FIT_SETTLE`], then stop.
    fn check_fit_test(&mut self) {
        if !self.state.fit_testing {
            return;
        }
        if self.fit_result_at.is_some_and(|t| t.elapsed() >= FIT_SETTLE) {
            self.stop_fit_test(None);
        } else if self.fit_result_at.is_none() && self.fit_started.is_some_and(|t| t.elapsed() >= FIT_TIMEOUT) {
            self.stop_fit_test(Some("フィット感検出の結果が届きませんでした".into()));
        }
    }

    fn query_all(&mut self, ids: &[u16]) {
        for &id in ids {
            if !self.exchange(id, &[], DEFAULT_TIMEOUT) {
                return;
            }
        }
    }

    /// Setters get no acknowledgement of their own on the Air6 Pro: wait briefly (collecting
    /// any notification), then read the value back.
    fn set(&mut self, id: u16, value: u8, readback: u16) {
        self.set_bytes(id, &[value], readback)
    }

    fn set_bytes(&mut self, id: u16, payload: &[u8], readback: u16) {
        if self.exchange(id, payload, SETTLE) {
            self.exchange(readback, &[], DEFAULT_TIMEOUT);
        }
        // Always report back: the GUI shows the new value optimistically and must be
        // corrected when the earbuds refuse (e.g. ANC while they sit in the case).
        if self.dev.is_some() {
            self.emit(Event::State(self.state.clone()));
        }
    }
}
