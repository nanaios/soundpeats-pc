//! What we know about the earbuds, updated from every frame they send.
//!
//! The Air6 Pro answers setters with the matching *getter* frame (sometimes later, as a
//! notification), and touch controls produce the same frames, so responses and notifications
//! are handled the same way: whatever arrives updates the state.

use crate::proto::qtil::{self, EqBand, Fit};
use crate::proto::{self, Firmware, Frame, NoiseControl, cmd};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceState {
    pub firmware: Option<Firmware>,
    pub battery_left: Option<u8>,
    pub battery_right: Option<u8>,
    pub battery_case: Option<u8>,
    pub noise_control: Option<NoiseControl>,
    /// `(scene id, active)`
    pub anc_scenes: Vec<(u8, bool)>,
    pub transparency_scenes: Vec<(u8, bool)>,
    pub game_mode: Option<bool>,
    pub wear_detection: Option<bool>,
    pub touch_disabled: Option<bool>,
    pub multipoint: Option<bool>,
    pub ldac: Option<bool>,
    pub le_audio: Option<bool>,
    /// `(gesture, action)`
    pub key_mapping: Vec<(u8, u8)>,
    pub dolby: Option<bool>,
    /// Volume of the prompt tones, 0–100.
    pub prompt_volume: Option<u8>,
    /// `proto::VOICE_LANGUAGES` code.
    pub voice_language: Option<u8>,
    pub drainage: Option<bool>,
    pub ring_left: Option<bool>,
    pub ring_right: Option<bool>,
    /// Qualcomm EQ (GAIA v3 music processing): preset ids the earbuds offer, the selected one
    /// (`qtil::PRESET_OFF`, `qtil::PRESET_USER` or a numbered preset) and the user EQ bands.
    pub eq_presets: Vec<u8>,
    pub eq_selected: Option<u8>,
    pub eq_bands: Vec<EqBand>,
    /// Last fit test result `(left, right)`.
    pub fit: Option<(Fit, Fit)>,
    /// A fit test is running (kept by the controller, not reported by the earbuds).
    pub fit_testing: bool,
}

/// Queries that fill [`DeviceState`] (the Qualcomm EQ is read separately, see
/// [`EQ_QUERIES`]). The key mapping stays last: tools treat it as "everything was read".
pub const STATE_QUERIES: &[u16] = &[
    cmd::GET_FIRMWARE_VERSION,
    cmd::GET_LEFT_BATTERY,
    cmd::GET_RIGHT_BATTERY,
    cmd::GET_CASE_BATTERY,
    cmd::GET_NOISE_CANCELLATION_MODE,
    cmd::GET_NOISE_CANCELLATION_SCENE,
    cmd::GET_TRANSPARENCY_SCENE_MODE,
    cmd::GET_GAME_MODE_STATUS,
    cmd::GET_IN_EAR_DETECTION_STATUS,
    cmd::GET_TOUCH_DISABLE_STATUS,
    cmd::GET_1TO2_STATUS,
    cmd::GET_LDAC_STATUS,
    cmd::GET_LE_AUDIO_STATUS,
    cmd::GET_DOLBY_EFFECT_STATUS,
    cmd::GET_PROMPT_VOLUME,
    cmd::GET_VOICE_LANGUAGE,
    cmd::GET_WATER_DRAINAGE_STATUS,
    cmd::GET_LEFT_EAR_RING_STATUS,
    cmd::GET_RIGHT_EAR_RING_STATUS,
    cmd::GET_CUSTOM_OPERATION_MAPPING,
];

/// Qualcomm EQ queries `(music processing command, payload)`. The user bands are read with
/// `[0, count - 1]` once the band count is known (5 on the Air6 Pro).
pub const EQ_QUERIES: &[u8] = &[qtil::EQ_GET_PRESETS, qtil::EQ_GET_SELECTED, qtil::EQ_GET_USER_BAND_COUNT];

pub const BATTERY_QUERIES: &[u16] = &[cmd::GET_LEFT_BATTERY, cmd::GET_RIGHT_BATTERY, cmd::GET_CASE_BATTERY];

impl DeviceState {
    /// Applies one frame; returns whether anything changed.
    pub fn apply(&mut self, f: &Frame) -> bool {
        let before = self.clone();
        if f.vendor == proto::VENDOR_QTIL {
            self.apply_qtil(f);
            return *self != before;
        }
        if !f.is_response() {
            return false;
        }
        match f.id() {
            cmd::GET_FIRMWARE_VERSION => self.firmware = proto::firmware(f),
            cmd::GET_LEFT_BATTERY => self.battery_left = proto::battery_percent(f),
            cmd::GET_RIGHT_BATTERY => self.battery_right = proto::battery_percent(f),
            cmd::GET_CASE_BATTERY => self.battery_case = proto::battery_percent(f),
            cmd::GET_NOISE_CANCELLATION_MODE => {
                if let Some(m) = proto::noise_control(f) {
                    self.noise_control = Some(m);
                }
            }
            cmd::GET_NOISE_CANCELLATION_SCENE => {
                if let Some(s) = proto::scenes(f) {
                    self.anc_scenes = s;
                }
            }
            cmd::GET_TRANSPARENCY_SCENE_MODE => {
                if let Some(s) = proto::scenes(f) {
                    self.transparency_scenes = s;
                }
            }
            cmd::GET_GAME_MODE_STATUS => self.game_mode = proto::switch_state(f).or(self.game_mode),
            cmd::GET_IN_EAR_DETECTION_STATUS => self.wear_detection = proto::switch_state(f).or(self.wear_detection),
            cmd::GET_TOUCH_DISABLE_STATUS => self.touch_disabled = proto::switch_state(f).or(self.touch_disabled),
            cmd::GET_1TO2_STATUS => self.multipoint = proto::switch_state(f).or(self.multipoint),
            cmd::GET_LDAC_STATUS => self.ldac = proto::switch_state(f).or(self.ldac),
            cmd::GET_LE_AUDIO_STATUS => self.le_audio = proto::switch_state(f).or(self.le_audio),
            cmd::GET_CUSTOM_OPERATION_MAPPING => {
                if let Some(m) = proto::key_mapping(f) {
                    self.key_mapping = m;
                }
            }
            cmd::GET_DOLBY_EFFECT_STATUS => self.dolby = proto::dolby(f).or(self.dolby),
            cmd::GET_PROMPT_VOLUME => self.prompt_volume = proto::percent(f).or(self.prompt_volume),
            cmd::GET_VOICE_LANGUAGE => self.voice_language = proto::voice_language(f).or(self.voice_language),
            cmd::GET_WATER_DRAINAGE_STATUS => self.drainage = proto::switch_state(f).or(self.drainage),
            cmd::GET_LEFT_EAR_RING_STATUS => self.ring_left = proto::switch_state(f).or(self.ring_left),
            cmd::GET_RIGHT_EAR_RING_STATUS => self.ring_right = proto::switch_state(f).or(self.ring_right),
            _ => {}
        }
        *self != before
    }

    fn apply_qtil(&mut self, f: &Frame) {
        let Some((feature, kind, id)) = qtil::split(f) else { return };
        let p = &f.payload;
        match (feature, kind, id) {
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_PRESETS) => {
                self.eq_presets = qtil::presets(p);
            }
            // SELECT answers with the preset it selected; the change notification carries it too.
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_SELECTED | qtil::EQ_SELECT)
            | (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_NOTIFICATION, qtil::EQ_NOTIFY_SET_CHANGE) => {
                if let Some(&id) = p.first() {
                    self.eq_selected = Some(id);
                }
            }
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::TYPE_RESPONSE, qtil::EQ_GET_USER_BANDS) => {
                for band in qtil::user_bands(p).unwrap_or_default() {
                    match self.eq_bands.iter_mut().find(|b| b.index == band.index) {
                        Some(b) => *b = band,
                        None => self.eq_bands.push(band),
                    }
                }
                self.eq_bands.sort_by_key(|b| b.index);
            }
            (qtil::FEATURE_EARBUD_FIT, qtil::TYPE_NOTIFICATION, qtil::FIT_NOTIFY_RESULT) if p.len() >= 2 => {
                self.fit = Some((qtil::fit(p[0]), qtil::fit(p[1])));
            }
            _ => {}
        }
    }

    /// The Qualcomm EQ was read and can be used.
    pub fn has_eq(&self) -> bool {
        !self.eq_presets.is_empty() && self.eq_selected.is_some()
    }

    pub fn active_anc_scene(&self) -> Option<u8> {
        self.anc_scenes.iter().find(|s| s.1).map(|s| s.0)
    }

    pub fn active_transparency_scene(&self) -> Option<u8> {
        self.transparency_scenes.iter().find(|s| s.1).map(|s| s.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(command: u16, payload: &[u8]) -> Frame {
        Frame { vendor: 0x000A, command, payload: payload.to_vec() }
    }

    #[test]
    fn notifications_update_state() {
        let mut s = DeviceState::default();
        // touch control notification seen on the real device: ANC on
        assert!(s.apply(&resp(0x8310, &[0, 1])));
        assert_eq!(s.noise_control, Some(NoiseControl::Anc));
        assert!(!s.apply(&resp(0x8310, &[0, 1])));
        assert!(s.apply(&resp(0x8324, &[0x00, 0x11, 0x00, 0x12, 0x01, 0x13, 0x00])));
        assert_eq!(s.active_anc_scene(), Some(0x12));
        assert!(s.apply(&resp(0x830E, &[0, 1])));
        assert_eq!(s.game_mode, Some(true));
        assert!(s.apply(&resp(0x8306, &[0, 90])));
        assert_eq!(s.battery_left, Some(90));
    }

    fn qtil_frame(command: u16, payload: &[u8]) -> Frame {
        Frame { vendor: proto::VENDOR_QTIL, command, payload: payload.to_vec() }
    }

    #[test]
    fn qualcomm_eq_and_fit() {
        let mut s = DeviceState::default();
        assert!(s.apply(&qtil_frame(0x0B01, &[0x08, 0, 1, 2, 3, 6, 8, 9, 0x3F])));
        assert!(!s.has_eq());
        assert!(s.apply(&qtil_frame(0x0B02, &[0])));
        assert!(s.has_eq());
        assert_eq!(s.eq_selected, Some(qtil::PRESET_OFF));
        // answer to SELECT
        assert!(s.apply(&qtil_frame(0x0B03, &[0x3F])));
        assert_eq!(s.eq_selected, Some(qtil::PRESET_USER));
        // all bands, then one band again with a new gain
        let all = [
            0x00, 0x04, 0x00, 0x78, 0x0B, 0x33, 0x0D, 0x00, 0x00, 0x01, 0xF4, 0x0B, 0x33, 0x0D, 0x00, 0x00, 0x05, 0xDC, 0x0B,
            0x33, 0x0D, 0x00, 0x00, 0x13, 0x88, 0x0B, 0x33, 0x0D, 0x00, 0x00, 0x2E, 0xE0, 0x0B, 0x33, 0x0D, 0x00, 0x00,
        ];
        assert!(s.apply(&qtil_frame(0x0B05, &all)));
        assert_eq!(s.eq_bands.len(), 5);
        assert!(s.apply(&qtil_frame(0x0B05, &[0x01, 0x01, 0x01, 0xF4, 0x0B, 0x33, 0x0D, 0xFF, 0x4C])));
        assert_eq!(s.eq_bands.len(), 5);
        assert_eq!(s.eq_bands[1].gain_db(), -3.0);
        // an error answer changes nothing
        assert!(!s.apply(&qtil_frame(0x0B82, &[1])));
        // fit test notification: left good, right bad
        assert!(s.apply(&qtil_frame(0x1280, &[1, 2])));
        assert_eq!(s.fit, Some((Fit::Good, Fit::Bad)));
    }

    #[test]
    fn new_settings() {
        let mut s = DeviceState::default();
        assert!(s.apply(&resp(0x8348, &[0, 1, 1])));
        assert_eq!(s.dolby, Some(true));
        assert!(s.apply(&resp(0x8319, &[0, 35])));
        assert_eq!(s.prompt_volume, Some(35));
        assert!(s.apply(&resp(0x8350, &[0, 0])));
        assert_eq!(s.drainage, Some(false));
        assert!(s.apply(&resp(0x834A, &[0, 1])));
        assert_eq!(s.ring_left, Some(true));
    }

    #[test]
    fn ignores_requests_and_garbage() {
        let mut s = DeviceState::default();
        assert!(!s.apply(&resp(0x0310, &[0, 1])));
        assert!(!s.apply(&resp(0x8310, &[0, 9])));
        assert_eq!(s.noise_control, None);
    }
}
