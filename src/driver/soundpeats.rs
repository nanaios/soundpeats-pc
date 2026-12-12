//! Driver for SOUNDPEATS' own protocol, which nearly all models speak.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::{Answer, Driver, Problem};
use crate::device::Device;
use crate::feature::{EFFECTS, Fit, Level, NoiseControl, RUNNING, Setting, Switch};
use crate::link::LinkKind;
use crate::model::{Chip, Model};
use crate::proto::{self, Frame, cmd, qtil};
use crate::state::DeviceState;
use crate::{Result, err};

/// Fit test: the result counts once no newer one came for this long; give up when nothing
/// came at all.
const FIT_SETTLE: Duration = Duration::from_secs(1);
const FIT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Soundpeats {
    dev: Device,
    model: Model,
    state: DeviceState,
    /// Last answer to each query.
    answers: BTreeMap<u16, Vec<u8>>,
    /// Qualcomm GAIA v3 features `(feature, version)`.
    gaia: Vec<(u8, u8)>,
    fit: Option<FitRun>,
    /// Last look at what is running.
    looked: Instant,
}

struct FitRun {
    started: Instant,
    /// When the last result came.
    result: Option<Instant>,
    /// Noise control was switched off for the test: what to go back to.
    restore: Option<NoiseControl>,
}

impl Soundpeats {
    pub fn new(dev: Device, model: Model) -> Self {
        Soundpeats {
            dev,
            model,
            state: DeviceState::default(),
            answers: BTreeMap::new(),
            gaia: Vec::new(),
            fit: None,
            looked: Instant::now(),
        }
    }

    /// Runs something on the device, then takes in everything that arrived meanwhile.
    fn run<T>(&mut self, f: impl FnOnce(&mut Device) -> Result<T>) -> Result<T> {
        let result = f(&mut self.dev);
        for frame in std::mem::take(&mut self.dev.unsolicited) {
            self.apply(&frame);
        }
        if result.is_ok() && self.dev.is_closed() {
            return err("the earbuds closed the connection");
        }
        result
    }

    /// Sends one command; returns whether it was answered within `wait`.
    fn request(&mut self, id: u16, payload: &[u8], wait: Duration) -> Result<bool> {
        let answer = self.run(|d| d.request(id, payload, wait))?;
        Ok(answer.inspect(|f| self.apply(f)).is_some())
    }

    fn query(&mut self, id: u16) -> Result<bool> {
        self.request(id, &[], self.dev.timing().answer)
    }

    /// Sends one Qualcomm GAIA v3 command. `None`: no answer, or an error.
    fn qtil(&mut self, feature: u8, id: u8, payload: &[u8]) -> Result<Option<Frame>> {
        let answer = self.run(|d| d.request_qtil(feature, id, payload))?.filter(|f| !qtil::is_error(f));
        Ok(answer.inspect(|f| self.apply(f)))
    }

    fn has_gaia(&self, feature: u8) -> bool {
        self.gaia.iter().any(|f| f.0 == feature)
    }

    fn wait(&mut self, duration: Duration) -> Result<()> {
        self.run(|d| {
            let frames = d.listen(duration);
            d.unsolicited = frames;
            Ok(())
        })
    }

    /// Waits for a word about a change: until the earbuds tell that they took it (as if `query`
    /// had been sent), until they answer the command `id` itself, or for `limit`. Returns
    /// whether the new value is known.
    fn told(&mut self, setting: &Setting, id: u16, query: u16, limit: Duration) -> Result<bool> {
        let deadline = Instant::now() + limit;
        loop {
            if self.answers.contains_key(&query) && self.state.shows(setting) {
                return Ok(true);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if self.answers.remove(&id).is_some() || left.is_zero() {
                return Ok(false);
            }
            self.run(|d| {
                d.wait_any(left);
                Ok(())
            })?;
        }
    }

    /// Reads the switches that `which` likes again.
    fn read_switches(&mut self, which: impl Fn(Switch, bool) -> bool) -> Result<()> {
        let known = |&&(s, ..): &&(Switch, u16, u16)| self.state.switch(s).is_some_and(|on| which(s, on));
        let queries: Vec<u16> = proto::SWITCHES.iter().filter(known).map(|e| e.1).collect();
        self.run(|d| d.query_all(&queries)).map(drop)
    }

    /// Takes in a frame, be it an answer or something the earbuds sent on their own: changes
    /// made on the earbuds arrive as the answer to the matching query.
    fn apply(&mut self, f: &Frame) {
        if f.vendor == proto::VENDOR_QTIL {
            return self.apply_qtil(f);
        }
        if f.vendor != proto::VENDOR_DEFAULT {
            return;
        }
        let id = f.id();
        self.answers.insert(id, f.payload.clone());
        let s = &mut self.state;
        match id {
            cmd::GET_FIRMWARE_VERSION => {
                if let Some(firmware) = proto::firmware(f) {
                    self.model.set_code(&firmware.code);
                    s.firmware = Some(firmware);
                }
            }
            cmd::GET_LEFT_BATTERY => s.battery.left = proto::battery_percent(f),
            cmd::GET_RIGHT_BATTERY => s.battery.right = proto::battery_percent(f),
            cmd::GET_CASE_BATTERY => s.battery.case = proto::battery_percent(f),
            cmd::GET_NOISE_CANCELLATION_MODE => s.noise_control = proto::noise_control(f).or(s.noise_control),
            cmd::GET_NOISE_CANCELLATION_SCENE => s.anc_scenes = proto::scenes(f).unwrap_or_default(),
            cmd::GET_TRANSPARENCY_SCENE_MODE => s.transparency_scenes = proto::scenes(f).unwrap_or_default(),
            cmd::GET_CUSTOM_OPERATION_MAPPING => s.key_mapping = proto::key_mapping(f).unwrap_or_default(),
            cmd::FIT_STATUS => {
                if let Some((left, right)) = proto::fit_result(f) {
                    self.fit_result(left, right);
                }
            }
            _ => {}
        }
        let s = &mut self.state;
        for &(switch, ..) in proto::SWITCHES.iter().filter(|e| e.1 == id && self.model.offers(e.0)) {
            match proto::switch_state(f) {
                Some(off) if switch == Switch::TouchControls => s.set_switch(switch, off == self.model.touch_inverted()),
                Some(on) => s.set_switch(switch, on),
                None => {}
            }
        }
        for &(level, _, at, _) in proto::LEVELS.iter().filter(|e| e.1 == id && self.model.offers_level(e.0)) {
            if let Some(&value) = f.payload.get(at) {
                s.set_level(level, value);
            }
        }
    }

    fn apply_qtil(&mut self, f: &Frame) {
        let Some((feature, kind, id)) = qtil::split(f) else { return };
        let p = &f.payload;
        let s = &mut self.state;
        match (feature, kind, id) {
            (qtil::FEATURE_BASIC, qtil::TYPE_RESPONSE, qtil::BASIC_GET_SUPPORTED_FEATURES) => self.gaia = qtil::supported_features(p),
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_PRESETS) => s.eq_presets = qtil::presets(p),
            // SELECT answers with the preset it selected; the change notification carries it too.
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_SELECTED | qtil::EQ_SELECT)
            | (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_NOTIFICATION, qtil::EQ_NOTIFY_SET_CHANGE) => {
                s.eq_selected = p.first().copied().or(s.eq_selected);
            }
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_USER_BANDS) => {
                for band in qtil::user_bands(p).unwrap_or_default() {
                    s.set_eq_band(band);
                }
            }
            (qtil::FEATURE_EARBUD_FIT, qtil::TYPE_NOTIFICATION, qtil::FIT_NOTIFY_RESULT) if p.len() >= 2 => {
                self.fit_result(Fit::from_code(p[0]), Fit::from_code(p[1]));
            }
            _ => {}
        }
    }

    // --- EQ ---------------------------------------------------------------------------------

    /// Reads the EQ, where the earbuds have one that can be read.
    fn read_eq(&mut self) -> Result<()> {
        const MP: u8 = qtil::FEATURE_MUSIC_PROCESSING;
        for id in [qtil::EQ_GET_PRESETS, qtil::EQ_GET_SELECTED] {
            if self.qtil(MP, id, &[])?.is_none() {
                return Ok(());
            }
        }
        let count = self.qtil(MP, qtil::EQ_GET_USER_BAND_COUNT, &[])?;
        if let Some(&n @ 1..) = count.as_ref().and_then(|f| f.payload.first()) {
            self.qtil(MP, qtil::EQ_GET_USER_BANDS, &[0, n - 1])?;
        }
        Ok(())
    }

    /// The earbuds answer EQ writes at once but apply them ~0.2 s later (a read right after the
    /// answer still shows the old value), so wait before reading back.
    fn set_eq(&mut self, write: (u8, &[u8]), read: (u8, &[u8])) -> Result<Option<Problem>> {
        let taken = self.qtil(qtil::FEATURE_MUSIC_PROCESSING, write.0, write.1)?.is_some();
        self.wait(self.dev.timing().settle)?;
        self.qtil(qtil::FEATURE_MUSIC_PROCESSING, read.0, read.1)?;
        Ok((!taken).then_some(Problem::Eq))
    }

    // --- Fit test ---------------------------------------------------------------------------

    fn start_fit_test(&mut self) -> Result<Option<Problem>> {
        if self.fit.is_some() || !self.state.fit_test {
            return Ok(None);
        }
        let mut restore = None;
        if let Some(mode) = self.state.noise_control
            && mode != NoiseControl::Off
            && !self.model.fit_keeps_noise_control()
        {
            self.set(&Setting::NoiseControl(NoiseControl::Off))?;
            self.wait(self.dev.timing().before_fit_test)?;
            restore = Some(mode);
        }
        self.state.fit = None;
        self.state.fit_testing = true;
        self.fit = Some(FitRun { started: Instant::now(), result: None, restore });
        let started = if self.has_gaia(qtil::FEATURE_EARBUD_FIT) {
            // Notifications only arrive for features that were registered.
            self.qtil(qtil::FEATURE_BASIC, qtil::BASIC_REGISTER_NOTIFICATION, &[qtil::FEATURE_EARBUD_FIT])?;
            self.qtil(qtil::FEATURE_EARBUD_FIT, qtil::FIT_SET_TEST, &[1])?.is_some()
        } else {
            self.request(cmd::FIT_STATUS, &[1], self.dev.timing().settle)?;
            true
        };
        if started {
            return Ok(None);
        }
        self.stop_fit_test()?;
        Ok(Some(Problem::FitTest))
    }

    fn fit_result(&mut self, left: Fit, right: Fit) {
        if let Some(run) = &mut self.fit {
            run.result = Some(Instant::now());
            self.state.fit = Some((left, right));
        }
    }

    fn stop_fit_test(&mut self) -> Result<()> {
        let Some(run) = self.fit.take() else { return Ok(()) };
        self.state.fit_testing = false;
        if self.has_gaia(qtil::FEATURE_EARBUD_FIT) {
            self.qtil(qtil::FEATURE_EARBUD_FIT, qtil::FIT_SET_TEST, &[0])?;
        } else {
            self.request(cmd::FIT_STATUS, &[0], self.dev.timing().settle)?;
        }
        if let Some(mode) = run.restore {
            self.set(&Setting::NoiseControl(mode))?;
        }
        Ok(())
    }

    /// Ends the test once the result has settled, or when none came.
    fn check_fit_test(&mut self) -> Result<Option<Problem>> {
        let Some(run) = &self.fit else { return Ok(None) };
        let settled = run.result.is_some_and(|t| t.elapsed() >= FIT_SETTLE);
        let failed = run.result.is_none() && run.started.elapsed() >= FIT_TIMEOUT;
        if settled || failed {
            self.stop_fit_test()?;
        }
        Ok(failed.then_some(Problem::NoFitResult))
    }
}

/// How to change a setting and how to read it back: `(command, payload, query)`. EQ settings
/// go another way.
fn command_for(setting: &Setting, model: &Model) -> Option<(u16, Vec<u8>, u16)> {
    Some(match *setting {
        Setting::NoiseControl(mode) => {
            (cmd::SET_NOISE_CANCELLATION_MODE, vec![proto::noise_control_code(mode)], cmd::GET_NOISE_CANCELLATION_MODE)
        }
        Setting::AncScene(id) => (cmd::SET_NOISE_CANCELLATION_SCENE, vec![id], cmd::GET_NOISE_CANCELLATION_SCENE),
        Setting::TransparencyScene(id) => (cmd::SET_TRANSPARENCY_SCENE_MODE, vec![id], cmd::GET_TRANSPARENCY_SCENE_MODE),
        Setting::Switch(s, on) => {
            let &(_, get, set) = proto::SWITCHES.iter().find(|e| e.0 == s)?;
            let on = if s == Switch::TouchControls { on == model.touch_inverted() } else { on };
            (set, vec![on.into()], get)
        }
        Setting::Level(l, value) => {
            let &(_, get, _, set) = proto::LEVELS.iter().find(|e| e.0 == l)?;
            (set, vec![value], get)
        }
        Setting::KeyMapping(gesture, action) => {
            (cmd::SET_CUSTOM_OPERATION_MAPPING, vec![gesture, action], cmd::GET_CUSTOM_OPERATION_MAPPING)
        }
        Setting::EqPreset(_) | Setting::EqGain(..) => return None,
    })
}

impl Driver for Soundpeats {
    fn link(&self) -> LinkKind {
        self.dev.kind()
    }

    fn model(&self) -> &Model {
        &self.model
    }

    fn state(&self) -> &DeviceState {
        &self.state
    }

    fn read_all(&mut self, progress: &mut dyn FnMut(&Model, &DeviceState)) -> Result<()> {
        // The version comes first: it names the model, which decides how to read the rest.
        // Every model has it, so without an answer there is nobody to talk to.
        let mut tries = 3;
        while !self.query(cmd::GET_FIRMWARE_VERSION)? {
            tries -= 1;
            if tries == 0 {
                return err("the earbuds do not answer");
            }
        }
        if self.model.chip.is_none() && self.dev.is_bare() {
            self.model.chip = Some(Chip::Qualcomm);
        }
        let silent = self.run(|d| d.query_all(proto::QUERIES))?;
        progress(&self.model, &self.state);
        // An answer can get lost, so what was silent gets a second chance.
        self.run(|d| d.query_all(&silent))?;

        // Only Qualcomm models know these.
        if self.model.is_qualcomm() {
            self.qtil(qtil::FEATURE_BASIC, qtil::BASIC_GET_SUPPORTED_FEATURES, &[])?;
            if self.has_gaia(qtil::FEATURE_MUSIC_PROCESSING) {
                self.read_eq()?;
            }
        }
        self.state.fit_test = self.has_gaia(qtil::FEATURE_EARBUD_FIT) || self.model.has_fit_command();
        Ok(())
    }

    fn read_battery(&mut self) -> Result<()> {
        self.run(|d| d.query_all(proto::BATTERY_QUERIES)).map(drop)
    }

    fn set(&mut self, setting: &Setting) -> Result<Option<Problem>> {
        let timing = self.dev.timing();
        match *setting {
            Setting::EqPreset(id) => return self.set_eq((qtil::EQ_SELECT, &[id]), (qtil::EQ_GET_SELECTED, &[])),
            Setting::EqGain(band, gain) => {
                let write = qtil::user_gain_payload(band, gain);
                return self.set_eq((qtil::EQ_SET_USER_GAINS, &write), (qtil::EQ_GET_USER_BANDS, &[band, band]));
            }
            _ => {}
        }
        let Some((id, payload, query)) = command_for(setting, &self.model) else { return Ok(None) };
        // Never send a change twice: that would repeat what it does.
        self.answers.remove(&id);
        self.answers.remove(&query);
        self.run(|d| d.send(&Frame::request(id, &payload)))?;
        if matches!(*setting, Setting::Switch(s, _) if self.model.restarts_after(s)) {
            return self.wait(timing.settle).map(|()| None);
        }
        // Some changes are answered, some make the earbuds tell the new value, others happen
        // without a word. So read back, twice if it takes a moment to show.
        for wait in [timing.settle, timing.settle_more] {
            if self.told(setting, id, query, wait)? {
                break;
            }
            self.query(query)?;
            if self.state.shows(setting) {
                break;
            }
        }
        if let Setting::Switch(changed, _) = *setting
            && EFFECTS.contains(&changed)
        {
            self.read_switches(|s, _| s != changed && EFFECTS.contains(&s))?;
        } else if let Setting::Level(Level::PanoramicSound, _) = setting {
            self.read_switches(|s, _| EFFECTS.contains(&s))?;
        }
        Ok(None)
    }

    fn fit_test(&mut self, start: bool) -> Result<Option<Problem>> {
        if start { self.start_fit_test() } else { self.stop_fit_test().map(|()| None) }
    }

    fn listen(&mut self, wait: Duration) -> Result<Option<Problem>> {
        self.wait(wait)?;
        // Not all earbuds say when something has stopped.
        if self.looked.elapsed() >= self.dev.timing().running {
            self.read_switches(|s, on| on && RUNNING.contains(&s))?;
            self.looked = Instant::now();
        }
        self.check_fit_test()
    }

    fn answers(&mut self) -> Result<Vec<Answer>> {
        let all: Vec<u16> = [cmd::GET_FIRMWARE_VERSION].iter().chain(proto::QUERIES).chain(proto::EXTRA_QUERIES).copied().collect();
        let silent = self.run(|d| d.query_all(&all))?;
        self.run(|d| d.query_all(&silent))?;
        let mut out: Vec<Answer> = all
            .iter()
            .map(|&id| Answer {
                query: format!("{id:04X} {}", proto::command_name(id).unwrap_or("?")),
                payload: self.answers.get(&id).cloned(),
            })
            .collect();
        if !self.gaia.is_empty() {
            let payload = self.gaia.iter().flat_map(|f| [f.0, f.1]).collect();
            out.push(Answer { query: "GAIA v3 features".into(), payload: Some(payload) });
        }
        Ok(out)
    }
}
