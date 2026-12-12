//! Qualcomm GAIA v3 ("QTIL") features, sent with vendor [`VENDOR_QTIL`].
//!
//! A command id is `feature(7 bits) << 9 | packet type(2 bits) << 7 | command(7 bits)`. Answers
//! come back with the same feature and command and the type set to response or error; there is
//! no `0x8000` bit.
//!
//! Only Qualcomm models have these, and not all of them have all features: ask for
//! [`supported_features`] first.

use super::{Frame, VENDOR_QTIL};

pub const FEATURE_BASIC: u8 = 0;
pub const FEATURE_MUSIC_PROCESSING: u8 = 5;
pub const FEATURE_EARBUD_FIT: u8 = 9;

pub const TYPE_COMMAND: u8 = 0;
pub const TYPE_NOTIFICATION: u8 = 1;
pub const TYPE_RESPONSE: u8 = 2;
pub const TYPE_ERROR: u8 = 3;

// Basic
pub const BASIC_GET_SUPPORTED_FEATURES: u8 = 1;
pub const BASIC_REGISTER_NOTIFICATION: u8 = 7;
// Music processing (EQ)
pub const EQ_GET_STATE: u8 = 0;
pub const EQ_GET_PRESETS: u8 = 1;
pub const EQ_GET_SELECTED: u8 = 2;
pub const EQ_SELECT: u8 = 3;
pub const EQ_GET_USER_BAND_COUNT: u8 = 4;
pub const EQ_GET_USER_BANDS: u8 = 5;
pub const EQ_SET_USER_GAINS: u8 = 6;
/// Music processing notifications (only sent once registered).
pub const EQ_NOTIFY_SET_CHANGE: u8 = 1;
// Earbud fit
pub const FIT_SET_TEST: u8 = 0;
pub const FIT_NOTIFY_RESULT: u8 = 0;

/// EQ preset ids with a meaning of their own; the rest only have numbers.
pub const PRESET_OFF: u8 = 0;
pub const PRESET_USER: u8 = 63;

/// Highest gain the user EQ accepts, in dB (Qualcomm's sample app uses ±12 dB).
pub const USER_GAIN_LIMIT_DB: f32 = 12.0;

pub const fn command(feature: u8, kind: u8, id: u8) -> u16 {
    ((feature as u16) << 9) | (((kind & 3) as u16) << 7) | (id as u16 & 0x7F)
}

/// `(feature, packet type, command)` of a QTIL frame, `None` for other vendors.
pub fn split(f: &Frame) -> Option<(u8, u8, u8)> {
    (f.vendor == VENDOR_QTIL).then_some(((f.command >> 9) as u8, ((f.command >> 7) & 3) as u8, (f.command & 0x7F) as u8))
}

pub fn request(feature: u8, id: u8, payload: &[u8]) -> Frame {
    Frame { vendor: VENDOR_QTIL, command: command(feature, TYPE_COMMAND, id), payload: payload.to_vec() }
}

/// True for the response or error that answers `(feature, id)`.
pub fn answers(f: &Frame, feature: u8, id: u8) -> bool {
    matches!(split(f), Some((fe, t, i)) if fe == feature && i == id && (t == TYPE_RESPONSE || t == TYPE_ERROR))
}

pub fn is_error(f: &Frame) -> bool {
    matches!(split(f), Some((_, TYPE_ERROR, _)))
}

/// `(feature, version)` pairs of a GET_SUPPORTED_FEATURES response (first byte: more to come).
pub fn supported_features(payload: &[u8]) -> Vec<(u8, u8)> {
    payload.get(1..).unwrap_or(&[]).as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect()
}

/// Preset ids from a GET_PRESETS response `[count, id...]`.
pub fn presets(payload: &[u8]) -> Vec<u8> {
    let n = payload.first().copied().unwrap_or(0) as usize;
    payload.get(1..).unwrap_or(&[]).iter().take(n).copied().collect()
}

/// One band of the user EQ, in the earbuds' own units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EqBand {
    pub index: u8,
    pub frequency_hz: u16,
    /// Q × 4096
    pub q_raw: u16,
    /// 13 = parametric EQ
    pub filter: u8,
    /// dB × 60
    pub gain_raw: i16,
}

impl EqBand {
    pub fn gain_db(&self) -> f32 {
        self.gain_raw as f32 / 60.0
    }
    pub fn q(&self) -> f32 {
        self.q_raw as f32 / 4096.0
    }
}

/// Bands of a GET_USER_BANDS response `[start, end, 7 bytes per band...]`.
pub fn user_bands(payload: &[u8]) -> Option<Vec<EqBand>> {
    let (&start, rest) = payload.split_first()?;
    let (_, rest) = rest.split_first()?;
    if rest.len() % 7 != 0 {
        return None;
    }
    Some(
        rest.as_chunks::<7>().0.iter()
            .enumerate()
            .map(|(i, b)| EqBand {
                index: start + i as u8,
                frequency_hz: u16::from_be_bytes([b[0], b[1]]),
                q_raw: u16::from_be_bytes([b[2], b[3]]),
                filter: b[4],
                gain_raw: i16::from_be_bytes([b[5], b[6]]),
            })
            .collect(),
    )
}

/// Gain in the earbuds' own unit, dB × 60.
pub fn gain_raw(gain_db: f32) -> i16 {
    (gain_db.clamp(-USER_GAIN_LIMIT_DB, USER_GAIN_LIMIT_DB) * 60.0).round() as i16
}

/// Payload of SET_USER_GAINS for one band.
pub fn user_gain_payload(band: u8, gain_db: f32) -> Vec<u8> {
    let g = gain_raw(gain_db);
    let mut p = vec![band, band];
    p.extend_from_slice(&g.to_be_bytes());
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::hex;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    // Captured from a real Air6 Pro on 2026-12-11.
    #[test]
    fn commands_and_answers() {
        assert_eq!(hex(&request(FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED, &[]).encode_bare()), "001D0A02");
        assert_eq!(command(FEATURE_EARBUD_FIT, TYPE_COMMAND, FIT_SET_TEST), 0x1200);
        assert_eq!(command(FEATURE_EARBUD_FIT, TYPE_NOTIFICATION, FIT_NOTIFY_RESULT), 0x1280);

        let ans = Frame::decode_bare(&unhex("001D0B0201")).unwrap();
        assert!(answers(&ans, FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED));
        assert!(!answers(&ans, FEATURE_MUSIC_PROCESSING, EQ_SELECT));
        assert!(!is_error(&ans));
        let err = Frame { vendor: VENDOR_QTIL, command: 0x0B82, payload: vec![1] };
        assert!(answers(&err, FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED) && is_error(&err));

        let feats = supported_features(&unhex("000D010C010901050108070103060207010005"));
        assert!(feats.contains(&(FEATURE_MUSIC_PROCESSING, 1)) && feats.contains(&(FEATURE_EARBUD_FIT, 1)));
        assert_eq!(presets(&unhex("08000102030608093F")), vec![0, 1, 2, 3, 6, 8, 9, 63]);
    }

    #[test]
    fn user_eq_bands() {
        let bands = user_bands(&unhex("000400780B330D00B401F40B330D000005DC0B330D000013880B330D00002EE00B330D0000")).unwrap();
        assert_eq!(bands.len(), 5);
        assert_eq!(bands[0].frequency_hz, 120);
        assert_eq!(bands[0].gain_db(), 3.0);
        assert!((bands[0].q() - 0.7).abs() < 0.001);
        assert_eq!(bands[4].index, 4);
        assert_eq!(bands[4].frequency_hz, 12000);
        assert_eq!(hex(&user_gain_payload(0, 3.0)), "000000B4");
        assert_eq!(hex(&user_gain_payload(2, -40.0)), "0202FD30"); // clamped to -12 dB
    }
}
