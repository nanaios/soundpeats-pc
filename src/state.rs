//! What is known about the connected earbuds. A value that is `None` (or an empty list) is
//! something the earbuds did not answer for: the model does not have it, and the GUI leaves it
//! out.

use crate::feature::{Fit, Level, NoiseControl, Setting, Switch};
use crate::proto::Firmware;
use crate::proto::qtil::{self, EqBand};

/// Charge in percent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Battery {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceState {
    pub firmware: Option<Firmware>,
    pub battery: Battery,
    pub noise_control: Option<NoiseControl>,
    /// `(scene id, active)`
    pub anc_scenes: Vec<(u8, bool)>,
    pub transparency_scenes: Vec<(u8, bool)>,
    switches: [Option<bool>; Switch::ALL.len()],
    levels: [Option<u8>; Level::ALL.len()],
    /// `(gesture, action)`, see `feature`.
    pub key_mapping: Vec<(u8, u8)>,
    /// EQ stored in the earbuds (Qualcomm models): preset ids they offer, the selected one
    /// (`qtil::PRESET_OFF`, `qtil::PRESET_USER` or a numbered preset) and the user EQ bands.
    pub eq_presets: Vec<u8>,
    pub eq_selected: Option<u8>,
    pub eq_bands: Vec<EqBand>,
    /// The earbuds have a fit test.
    pub fit_test: bool,
    pub fit_testing: bool,
    /// Last fit test result `(left, right)`.
    pub fit: Option<(Fit, Fit)>,
}

impl DeviceState {
    pub fn switch(&self, s: Switch) -> Option<bool> {
        self.switches[s as usize]
    }

    pub fn set_switch(&mut self, s: Switch, on: bool) {
        self.switches[s as usize] = Some(on);
    }

    pub fn level(&self, l: Level) -> Option<u8> {
        self.levels[l as usize]
    }

    /// Ignores values that make no sense (see [`Level::accepts`]).
    pub fn set_level(&mut self, l: Level, value: u8) {
        if l.accepts(value) {
            self.levels[l as usize] = Some(value);
        }
    }

    /// The EQ was read and can be used.
    pub fn has_eq(&self) -> bool {
        !self.eq_presets.is_empty() && self.eq_selected.is_some()
    }

    pub fn active_anc_scene(&self) -> Option<u8> {
        active(&self.anc_scenes)
    }

    pub fn active_transparency_scene(&self) -> Option<u8> {
        active(&self.transparency_scenes)
    }

    /// Adds or replaces one band of the user EQ.
    pub fn set_eq_band(&mut self, band: EqBand) {
        match self.eq_bands.iter_mut().find(|b| b.index == band.index) {
            Some(b) => *b = band,
            None => {
                self.eq_bands.push(band);
                self.eq_bands.sort_by_key(|b| b.index);
            }
        }
    }

    /// Puts a setting in place as if the earbuds had taken it. The GUI shows it at once; what
    /// the earbuds say afterwards replaces it.
    pub fn expect(&mut self, setting: &Setting) {
        match *setting {
            Setting::NoiseControl(mode) => self.noise_control = Some(mode),
            Setting::AncScene(id) => set_active(&mut self.anc_scenes, id),
            Setting::TransparencyScene(id) => set_active(&mut self.transparency_scenes, id),
            Setting::Switch(s, on) => self.set_switch(s, on),
            Setting::Level(l, value) => self.set_level(l, value),
            Setting::KeyMapping(gesture, action) => {
                if let Some(entry) = self.key_mapping.iter_mut().find(|e| e.0 == gesture) {
                    entry.1 = action;
                }
            }
            Setting::EqPreset(id) => self.eq_selected = Some(id),
            Setting::EqGain(index, gain) => {
                if let Some(band) = self.eq_bands.iter_mut().find(|b| b.index == index) {
                    band.gain_raw = qtil::gain_raw(gain);
                }
            }
        }
    }

    /// Whether this is already what `setting` asks for.
    pub fn shows(&self, setting: &Setting) -> bool {
        let mut wanted = self.clone();
        wanted.expect(setting);
        wanted == *self
    }
}

fn active(scenes: &[(u8, bool)]) -> Option<u8> {
    scenes.iter().find(|s| s.1).map(|s| s.0)
}

fn set_active(scenes: &mut [(u8, bool)], id: u8) {
    for s in scenes.iter_mut() {
        s.1 = s.0 == id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_show_at_once() {
        let mut s = DeviceState {
            noise_control: Some(NoiseControl::Off),
            anc_scenes: vec![(0x11, true), (0x12, false)],
            key_mapping: vec![(1, 2), (2, 1)],
            ..Default::default()
        };
        s.set_switch(Switch::GameMode, false);
        s.set_level(Level::PromptVolume, 35);
        for setting in [
            Setting::NoiseControl(NoiseControl::Anc),
            Setting::AncScene(0x12),
            Setting::KeyMapping(2, 6),
            Setting::Switch(Switch::GameMode, true),
            Setting::Level(Level::PromptVolume, 40),
        ] {
            assert!(!s.shows(&setting), "{setting:?}");
            s.expect(&setting);
            assert!(s.shows(&setting), "{setting:?}");
        }
        assert_eq!(s.active_anc_scene(), Some(0x12));
        assert_eq!(s.key_mapping, [(1, 2), (2, 6)]);
        assert_eq!(s.switch(Switch::GameMode), Some(true));
        assert_eq!(s.switch(Switch::Dolby), None);
    }

    #[test]
    fn senseless_levels_are_ignored() {
        let mut s = DeviceState::default();
        s.set_level(Level::DolbyMode, 0);
        assert_eq!(s.level(Level::DolbyMode), None);
        s.set_level(Level::DolbyMode, 2);
        s.set_level(Level::DolbyMode, 0);
        assert_eq!(s.level(Level::DolbyMode), Some(2));
    }
}
