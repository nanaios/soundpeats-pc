//! Driver for the models QCY builds.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::{Answer, Driver, Notifications, Problem};
use crate::feature::{Setting, Switch};
use crate::link::{Gatt, LinkKind, Timing};
use crate::model::Model;
use crate::proto::Firmware;
use crate::proto::qcy::{self, item};
use crate::state::{Battery, DeviceState};
use crate::{Result, Trace, err};

/// `(setting, item)`. The touch setting means "touch controls off" here.
const SWITCHES: &[(Switch, u8)] = &[
    (Switch::GameMode, item::GAME_MODE),
    (Switch::TouchControls, item::TOUCH_OFF),
    (Switch::Ldac, item::LDAC),
    (Switch::Multipoint, item::MULTIPOINT),
];

pub struct Qcy {
    gatt: Box<dyn Gatt>,
    notifications: Notifications,
    trace: Option<Trace>,
    timing: Timing,
    model: Model,
    state: DeviceState,
    /// Last value of each characteristic.
    values: BTreeMap<u16, Vec<u8>>,
}

impl Qcy {
    pub fn new(gatt: Box<dyn Gatt>, notifications: Notifications, model: Model, trace: Option<Trace>) -> Self {
        let timing = gatt.timing();
        Qcy { gatt, notifications, trace, timing, model, state: DeviceState::default(), values: BTreeMap::new() }
    }

    fn traced(&mut self, direction: &str, id: u16, bytes: &[u8]) {
        if let Some(t) = self.trace.as_mut() {
            t(&format!("{direction} {id:04X}"), bytes);
        }
    }

    fn read(&mut self, id: u16) -> Result<()> {
        let value = self.gatt.read(id)?;
        self.traced("RX", id, &value);
        self.apply(id, value);
        Ok(())
    }

    fn write(&mut self, id: u16, bytes: &[u8]) -> Result<()> {
        self.traced("TX", id, bytes);
        self.gatt.write(id, bytes)
    }

    fn wait(&mut self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while let Ok((id, value)) = self.notifications.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            self.traced("RX", id, &value);
            self.apply(id, value);
        }
    }

    fn apply(&mut self, id: u16, value: Vec<u8>) {
        let s = &mut self.state;
        match id {
            qcy::VERSION => {
                if let Some(firmware) = Firmware::parse(&value) {
                    self.model.set_code(&firmware.code);
                    s.firmware = Some(firmware);
                }
            }
            qcy::BATTERY => {
                let [left, right, case] = qcy::battery(&value);
                s.battery = Battery { left, right, case };
            }
            qcy::GESTURES => s.key_mapping = qcy::key_mapping(&value),
            qcy::SETTINGS => {
                for (id, value) in qcy::items(&value) {
                    let Some(&code) = value.first() else { continue };
                    if id == item::NOISE_CONTROL {
                        s.noise_control = qcy::noise_control(code).or(s.noise_control);
                    }
                    if let Some(&(switch, _)) = SWITCHES.iter().find(|e| e.1 == id) {
                        s.set_switch(switch, (code == 1) != (switch == Switch::TouchControls));
                    }
                }
            }
            _ => {}
        }
        self.values.insert(id, value);
    }

    fn set_switch(&mut self, s: Switch, on: bool) -> Result<()> {
        let Some(&(_, id)) = SWITCHES.iter().find(|e| e.0 == s) else { return Ok(()) };
        let on = on != (s == Switch::TouchControls);
        self.write(qcy::COMMAND, &qcy::packet(id, &[qcy::switch_code(id, on)]))
    }

    fn request(&mut self, id: u8) -> Result<()> {
        self.write(qcy::COMMAND, &qcy::packet(item::REQUEST, &[id]))?;
        self.wait(self.timing.settle);
        Ok(())
    }
}

impl Driver for Qcy {
    fn link(&self) -> LinkKind {
        LinkKind::Ble
    }

    fn model(&self) -> &Model {
        &self.model
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn read_all(&mut self, progress: &mut dyn FnMut(&Model, &DeviceState)) -> Result<()> {
        self.read(qcy::VERSION)?;
        if self.state.firmware.is_none() {
            return err("the earbuds sent no firmware version");
        }
        self.read(qcy::BATTERY)?;
        self.read(qcy::SETTINGS)?;
        self.read(qcy::GESTURES)?;
        // The packet above does not have these two; they come when asked for.
        self.request(item::LDAC)?;
        self.request(item::MULTIPOINT)?;
        progress(&self.model, &self.state);
        Ok(())
    }

    fn read_battery(&mut self) -> Result<()> {
        self.read(qcy::BATTERY)
    }

    fn set(&mut self, setting: &Setting) -> Result<Option<Problem>> {
        let read_back = match *setting {
            Setting::NoiseControl(mode) => {
                let Some(code) = qcy::noise_control_code(mode) else { return Ok(None) };
                self.write(qcy::COMMAND, &qcy::packet(item::NOISE_CONTROL, &[code]))?;
                qcy::SETTINGS
            }
            Setting::Switch(s @ (Switch::Ldac | Switch::Multipoint), on) => {
                // Only one of the two can be on.
                let other = if s == Switch::Ldac { Switch::Multipoint } else { Switch::Ldac };
                if on {
                    self.set_switch(other, false)?;
                    self.wait(self.timing.settle);
                }
                self.set_switch(s, on)?;
                self.wait(self.timing.settle);
                return Ok(None);
            }
            Setting::Switch(s, on) => {
                self.set_switch(s, on)?;
                qcy::SETTINGS
            }
            Setting::KeyMapping(gesture, action) => {
                let Some(pair) = qcy::key_mapping_payload(gesture, action) else { return Ok(None) };
                self.write(qcy::GESTURES, &pair)?;
                qcy::GESTURES
            }
            _ => return Ok(None),
        };
        self.wait(self.timing.settle);
        self.read(read_back)?;
        if !self.state.shows(setting) {
            self.wait(self.timing.settle_more);
            self.read(read_back)?;
        }
        Ok(None)
    }

    fn fit_test(&mut self, _start: bool) -> Result<Option<Problem>> {
        Ok(None)
    }

    fn listen(&mut self, wait: Duration) -> Result<Option<Problem>> {
        self.wait(wait);
        Ok(None)
    }

    fn answers(&mut self) -> Result<Vec<Answer>> {
        const NAMES: &[(u16, &str)] = &[
            (qcy::VERSION, "VERSION"),
            (qcy::BATTERY, "BATTERY"),
            (qcy::SETTINGS, "SETTINGS"),
            (qcy::GESTURES, "GESTURES"),
            (qcy::PROMPT_LANGUAGE, "PROMPT_LANGUAGE"),
            (qcy::EQ, "EQ"),
        ];
        let mut out = Vec::new();
        for &(id, name) in NAMES {
            // Not every model has every characteristic.
            let payload = self.read(id).ok().and_then(|()| self.values.get(&id).cloned());
            out.push(Answer { query: format!("QCY {id:04X} {name}"), payload });
        }
        for id in [item::LDAC, item::MULTIPOINT] {
            self.values.remove(&qcy::SETTINGS);
            self.request(id)?;
            out.push(Answer { query: format!("QCY item {id:02X}"), payload: self.values.get(&qcy::SETTINGS).cloned() });
        }
        Ok(out)
    }
}
