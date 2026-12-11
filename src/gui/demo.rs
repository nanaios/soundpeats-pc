//! `SOUNDPEATS_DEMO`: a made-up device state, so the screens can be looked at (and
//! screenshotted) without the earbuds. Nothing is sent in demo mode.

use peats::proto::qtil::{self, EqBand, Fit};
use peats::proto::{Firmware, NoiseControl};
use peats::state::DeviceState;

pub fn state() -> DeviceState {
    let band = |index, frequency_hz, gain_db: f32| EqBand {
        index,
        frequency_hz,
        q_raw: 0x0B33,
        filter: 13,
        gain_raw: (gain_db * 60.0) as i16,
    };
    DeviceState {
        firmware: Some(Firmware { code: "S27".into(), version: "v0.2.5".into(), raw: "S27_20260811_v0.2.5".into() }),
        battery_left: Some(80),
        battery_right: Some(90),
        battery_case: Some(35),
        noise_control: Some(NoiseControl::Anc),
        anc_scenes: vec![(0x11, true), (0x12, false), (0x13, false), (0x14, false), (0x16, false)],
        transparency_scenes: vec![(0x01, false), (0x02, true)],
        game_mode: Some(false),
        wear_detection: Some(true),
        touch_disabled: Some(false),
        multipoint: Some(true),
        ldac: Some(false),
        le_audio: Some(false),
        key_mapping: vec![(1, 3), (2, 3), (3, 6), (4, 5), (5, 8), (6, 4), (7, 7), (8, 7)],
        dolby: Some(true),
        prompt_volume: Some(35),
        voice_language: Some(3),
        drainage: Some(false),
        ring_left: Some(false),
        ring_right: Some(false),
        eq_presets: vec![qtil::PRESET_OFF, 1, 2, 3, 6, 8, 9, qtil::PRESET_USER],
        eq_selected: Some(qtil::PRESET_USER),
        eq_bands: vec![band(0, 120, 3.0), band(1, 500, 1.5), band(2, 1500, -1.0), band(3, 5000, 2.0), band(4, 12000, 4.5)],
        fit: Some((Fit::Good, Fit::Bad)),
        fit_testing: false,
    }
}
