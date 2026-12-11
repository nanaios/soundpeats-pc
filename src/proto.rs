//! Frame format, command ids and value decoding.
//!
//! SPP (RFCOMM) frame:  `FF 04 00 <len> | vendor(2) | command(2) | payload[len]`
//! BLE (GAIA GATT) frame: `vendor(2) | command(2) | payload` (no 4-byte header)
//!
//! A response carries `command | 0x8000`; its payload is `[status, value...]`.

pub const SOF: u8 = 0xFF;
/// Version byte the app puts in requests. The earbuds answer with 0x03.
pub const TX_VERSION: u8 = 0x04;
pub const VENDOR_DEFAULT: u16 = 0x000A;
/// Qualcomm's own GAIA v3 vendor id (QTIL). The app uses it for its EQ commands; the earbuds
/// also answer the standard Qualcomm features under it (see [`qtil`]).
pub const VENDOR_QTIL: u16 = 0x001D;
/// Vendor id the app uses for the EQ commands only.
pub const VENDOR_EQ: u16 = VENDOR_QTIL;
pub const RESPONSE_BIT: u16 = 0x8000;
const SPP_HEADER: usize = 8;

macro_rules! commands {
    ($($name:ident = $val:literal),* $(,)?) => {
        /// Command ids.
        pub mod cmd {
            $(pub const $name: u16 = $val;)*
        }
        /// Name of a command id; the response bit is ignored.
        pub fn command_name(id: u16) -> Option<&'static str> {
            match id & !RESPONSE_BIT {
                $($val => Some(stringify!($name)),)*
                _ => None,
            }
        }
    };
}

commands! {
    HEARTBEAT = 255,
    RESET = 773,
    GET_LEFT_BATTERY = 774,
    GET_RIGHT_BATTERY = 775,
    GET_FIRMWARE_VERSION = 777,
    GET_LIGHT_EFFECT_STATUS = 778,
    SET_LIGHT_EFFECT = 779,
    GET_IN_EAR_DETECTION_STATUS = 780,
    SET_IN_EAR_DETECTION = 781,
    GET_GAME_MODE_STATUS = 782,
    SET_GAME_MODE = 783,
    GET_NOISE_CANCELLATION_MODE = 784,
    SET_NOISE_CANCELLATION_MODE = 785,
    GET_TOUCH_DISABLE_STATUS = 786,
    SET_TOUCH_DISABLE = 787,
    GET_1TO2_STATUS = 788,
    SET_1TO2 = 789,
    RESTART = 790,
    GET_CLASSIC_BLUETOOTH_STATUS = 791,
    GET_PROMPT_VOLUME = 793,
    SET_PROMPT_VOLUME = 800,
    GET_VOICE_LANGUAGE = 801,
    SET_VOICE_LANGUAGE = 802,
    GET_CASE_BATTERY = 803,
    GET_NOISE_CANCELLATION_SCENE = 804,
    SET_NOISE_CANCELLATION_SCENE = 805,
    GET_EARPHONE_COLOR = 806,
    GET_MOVIE_MODE_STATUS = 807,
    SET_MOVIE_MODE = 808,
    GET_PANORAMIC_SOUND_MODE = 809,
    SET_PANORAMIC_SOUND_MODE = 816,
    GET_DYNAMIC_EQ_STATUS = 817,
    SET_DYNAMIC_EQ = 818,
    FIND_EARPHONES_DEPRECATED = 819,
    SET_LE_AUDIO = 820,
    GET_LE_AUDIO_STATUS = 821,
    SET_LE_AUDIO_BROADCAST = 822,
    GET_LE_AUDIO_BROADCAST_STATUS = 823,
    GET_LDAC_STATUS = 824,
    SET_LDAC = 825,
    SET_LEFT_EAR_RING = 826,
    SET_RIGHT_EAR_RING = 827,
    GET_DYNAMIC_BASS_STATUS = 828,
    SET_DYNAMIC_BASS = 829,
    SET_WATER_DRAINAGE = 830,
    GET_PERSONALIZED_VOLUME_STATUS = 832,
    SET_PERSONALIZED_VOLUME = 833,
    SET_LEFT_EAR_MEDIA_VOLUME = 836,
    SET_RIGHT_EAR_MEDIA_VOLUME = 837,
    GET_ADAPTIVE_VOLUME_STATUS = 838,
    SET_ADAPTIVE_VOLUME = 839,
    GET_DOLBY_EFFECT_STATUS = 840,
    SET_DOLBY_EFFECT = 841,
    GET_LEFT_EAR_RING_STATUS = 842,
    GET_RIGHT_EAR_RING_STATUS = 843,
    GET_TRANSPARENCY_SCENE_MODE = 844,
    SET_TRANSPARENCY_SCENE_MODE = 845,
    GET_HEARING_PROTECTION_STATUS = 846,
    SET_HEARING_PROTECTION = 847,
    GET_WATER_DRAINAGE_STATUS = 848,
    SEND_DEVICE_BT_ADDRESS = 849,
    GET_HISTORICAL_CONNECTED_DEVICES = 850,
    SET_DEVICE_CONNECTION_STATUS = 851,
    SET_DOLBY_MODEL = 852,
    GET_FALL_DETECTION_STATUS = 853,
    SET_FALL_DETECTION = 854,
    GET_SPACE_STATUS = 855,
    SET_SPACE_STATUS = 856,
    SET_SPACE_MODEL = 857,
    SET_DOLBY_SUPPORT = 866,
    FIT_STATUS = 867,
    GET_ANC_ENV_ADAPTIVE_STATUS = 868,
    SET_ANC_ENV_ADAPTIVE = 869,
    GET_INITIALIZATION_STATUS = 871,
    SET_INITIALIZATION_STATUS = 872,
    GET_PRIVACY_STATUS = 875,
    SET_PRIVACY = 876,
    GET_AUTO_SHUTDOWN_TIME = 878,
    SET_AUTO_SHUTDOWN_TIME = 879,
    GET_VOLUME_BALANCE = 885,
    SET_VOLUME_BALANCE = 886,
    GET_PHONE_CODEC = 887,
    AURACAST_CONTROL = 888,
    GET_CUSTOM_OPERATION_MAPPING = 938,
    SET_CUSTOM_OPERATION_MAPPING = 939,
    RESET_CUSTOM_OPERATION_MAPPING = 940,
    MODIFY_EQ_V1 = 3585,
    MODIFY_EQ_V2 = 3586,
}

/// Commands that wipe or reboot the earbuds. Tools must not send these by accident.
pub fn is_destructive(id: u16) -> bool {
    matches!(id & !RESPONSE_BIT, cmd::RESET | cmd::RESTART | cmd::RESET_CUSTOM_OPERATION_MAPPING)
}

/// Read-only queries the Air6 Pro answers (checked on the real device, fw v0.2.5).
pub const AIR6_PRO_QUERIES: &[u16] = &[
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
    cmd::GET_PROMPT_VOLUME,
    cmd::GET_VOICE_LANGUAGE,
    cmd::GET_EARPHONE_COLOR,
    cmd::GET_CUSTOM_OPERATION_MAPPING,
    cmd::GET_AUTO_SHUTDOWN_TIME,
    cmd::GET_VOLUME_BALANCE,
    cmd::GET_INITIALIZATION_STATUS,
    cmd::GET_DOLBY_EFFECT_STATUS,
    cmd::GET_HEARING_PROTECTION_STATUS,
    cmd::GET_CLASSIC_BLUETOOTH_STATUS,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub vendor: u16,
    pub command: u16,
    pub payload: Vec<u8>,
}

impl Frame {
    /// A request, built the same way as the official app does.
    pub fn request(command: u16, payload: &[u8]) -> Self {
        let vendor = match command {
            cmd::MODIFY_EQ_V1 | cmd::MODIFY_EQ_V2 => VENDOR_EQ,
            _ => VENDOR_DEFAULT,
        };
        Frame { vendor, command, payload: payload.to_vec() }
    }

    pub fn is_response(&self) -> bool {
        self.command & RESPONSE_BIT != 0
    }

    /// Command id without the response bit.
    pub fn id(&self) -> u16 {
        self.command & !RESPONSE_BIT
    }

    pub fn is_response_to(&self, request: u16) -> bool {
        self.command == request | RESPONSE_BIT
    }

    /// First payload byte of a response (always 0 on the Air6 Pro so far).
    pub fn status(&self) -> Option<u8> {
        self.payload.first().copied()
    }

    /// Response payload after the status byte.
    pub fn value(&self) -> &[u8] {
        self.payload.get(1..).unwrap_or(&[])
    }

    pub fn encode_spp(&self) -> Vec<u8> {
        assert!(self.payload.len() <= 255, "payload too long for one frame");
        let mut v = Vec::with_capacity(SPP_HEADER + self.payload.len());
        v.extend_from_slice(&[SOF, TX_VERSION, 0x00, self.payload.len() as u8]);
        v.extend_from_slice(&self.vendor.to_be_bytes());
        v.extend_from_slice(&self.command.to_be_bytes());
        v.extend_from_slice(&self.payload);
        v
    }

    pub fn encode_ble(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(4 + self.payload.len());
        v.extend_from_slice(&self.vendor.to_be_bytes());
        v.extend_from_slice(&self.command.to_be_bytes());
        v.extend_from_slice(&self.payload);
        v
    }

    /// One GATT notification is one frame.
    pub fn decode_ble(data: &[u8]) -> Option<Frame> {
        if data.len() < 4 {
            return None;
        }
        Some(Frame {
            vendor: u16::from_be_bytes([data[0], data[1]]),
            command: u16::from_be_bytes([data[2], data[3]]),
            payload: data[4..].to_vec(),
        })
    }
}

/// Reassembles SPP frames from a byte stream (reads may split or join frames).
#[derive(Default)]
pub struct SppDecoder {
    buf: Vec<u8>,
}

impl SppDecoder {
    pub fn push(&mut self, data: &[u8]) -> Vec<Frame> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            match self.buf.iter().position(|&b| b == SOF) {
                None => {
                    self.buf.clear();
                    break;
                }
                Some(s) => {
                    self.buf.drain(..s);
                }
            }
            if self.buf.len() < SPP_HEADER {
                break;
            }
            let len = self.buf[3] as usize;
            let checksum = self.buf[2] & 0x01 != 0;
            let total = SPP_HEADER + len + usize::from(checksum);
            if self.buf.len() < total {
                break;
            }
            let f: Vec<u8> = self.buf.drain(..total).collect();
            out.push(Frame {
                vendor: u16::from_be_bytes([f[4], f[5]]),
                command: u16::from_be_bytes([f[6], f[7]]),
                payload: f[SPP_HEADER..SPP_HEADER + len].to_vec(),
            });
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Values

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseControl {
    Off = 0,
    Anc = 1,
    Transparency = 2,
}

impl NoiseControl {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Off),
            1 => Some(Self::Anc),
            2 => Some(Self::Transparency),
            _ => None,
        }
    }
}

/// Battery percentage from a left/right/case battery response. The app treats anything
/// above 100 as unknown, and only trusts the case battery when the payload is 2 bytes long.
pub fn battery_percent(f: &Frame) -> Option<u8> {
    if f.id() == cmd::GET_CASE_BATTERY && f.payload.len() != 2 {
        return None;
    }
    f.value().first().copied().filter(|&p| p <= 100)
}

/// A 0/1 switch response.
pub fn switch_state(f: &Frame) -> Option<bool> {
    match f.value().first() {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    }
}

pub fn noise_control(f: &Frame) -> Option<NoiseControl> {
    f.value().first().and_then(|&c| NoiseControl::from_code(c))
}

/// Drops the first byte if it is 0.
fn strip_leading_zero(p: &[u8]) -> &[u8] {
    match p.first() {
        Some(0) => &p[1..],
        _ => p,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Firmware {
    /// Model code, `S27` for the Air6 Pro.
    pub code: String,
    pub version: String,
    pub raw: String,
}

/// `S27_20260811_v0.2.5` -> code `S27`, version `v0.2.5`.
pub fn firmware(f: &Frame) -> Option<Firmware> {
    let raw = String::from_utf8_lossy(strip_leading_zero(&f.payload)).into_owned();
    let code = raw.split('_').next()?.to_string();
    let version = raw.split('_').next_back()?.to_string();
    Some(Firmware { code, version, raw })
}

/// ANC / transparency scenes: `(scene id, active)` pairs.
pub fn scenes(f: &Frame) -> Option<Vec<(u8, bool)>> {
    let p = strip_leading_zero(&f.payload);
    if !p.len().is_multiple_of(2) {
        return None;
    }
    Some(p.chunks(2).map(|c| (c[0], c[1] == 1)).collect())
}

pub fn active_scene(f: &Frame) -> Option<u8> {
    scenes(f)?.into_iter().find(|&(_, on)| on).map(|(id, _)| id)
}

/// Touch gestures.
pub fn gesture_name(code: u8) -> &'static str {
    match code {
        1 => "L tap",
        2 => "R tap",
        3 => "L double tap",
        4 => "R double tap",
        5 => "L triple tap",
        6 => "R triple tap",
        7 => "L long press",
        8 => "R long press",
        _ => "?",
    }
}

/// Touch actions.
pub fn action_name(code: u8) -> &'static str {
    match code {
        1 => "volume up",
        2 => "volume down",
        3 => "play/pause",
        4 => "game mode",
        5 => "previous track",
        6 => "next track",
        7 => "ANC switch",
        8 => "voice assistant",
        _ => "?",
    }
}

/// Touch mapping: `(gesture, action)` pairs.
pub fn key_mapping(f: &Frame) -> Option<Vec<(u8, u8)>> {
    let p = strip_leading_zero(&f.payload);
    if !p.len().is_multiple_of(2) {
        return None;
    }
    Some(p.chunks(2).map(|c| (c[0], c[1])).collect())
}

/// Dolby Audio switch from a 840 response `[status, on, mode]` (mode 1 = music, 2 = movie).
pub fn dolby(f: &Frame) -> Option<bool> {
    switch_state(f)
}

/// 0–100 value (prompt volume) from a response.
pub fn percent(f: &Frame) -> Option<u8> {
    f.value().first().copied().filter(|&p| p <= 100)
}

/// Prompt language codes.
pub const VOICE_LANGUAGES: &[(u8, &str)] = &[
    (0, "English"),
    (1, "Chinese"),
    (2, "German"),
    (3, "Japanese"),
    (4, "French"),
    (5, "Spanish"),
    (6, "Italian"),
];

pub fn voice_language(f: &Frame) -> Option<u8> {
    f.value().first().copied().filter(|&c| VOICE_LANGUAGES.iter().any(|l| l.0 == c))
}

/// Qualcomm GAIA v3 ("QTIL") features, sent with vendor [`VENDOR_QTIL`].
///
/// A command id is `feature(7 bits) << 9 | packet type(2 bits) << 7 | command(7 bits)`
/// (`V3Command` in Qualcomm's gaiaclient library). Answers come back with the same feature and
/// command and the type set to response or error; there is no `0x8000` bit.
pub mod qtil {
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

    /// Payload of SET_USER_GAINS for one band.
    pub fn user_gain_payload(band: u8, gain_db: f32) -> Vec<u8> {
        let g = (gain_db.clamp(-USER_GAIN_LIMIT_DB, USER_GAIN_LIMIT_DB) * 60.0).round() as i16;
        let mut p = vec![band, band];
        p.extend_from_slice(&g.to_be_bytes());
        p
    }

    /// Result of one earbud in a fit test notification `[left, right]`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Fit {
        Good,
        Bad,
        Failed,
        Unknown(u8),
    }

    pub fn fit(code: u8) -> Fit {
        match code {
            1 => Fit::Good,
            2 => Fit::Bad,
            3 => Fit::Failed,
            c => Fit::Unknown(c),
        }
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    // Frames below were captured from the real Air6 Pro on 2026-12-10.

    #[test]
    fn encodes_requests_like_the_app() {
        assert_eq!(hex(&Frame::request(cmd::GET_FIRMWARE_VERSION, &[]).encode_spp()), "FF040000000A0309");
        assert_eq!(hex(&Frame::request(cmd::SET_NOISE_CANCELLATION_MODE, &[1]).encode_spp()), "FF040001000A031101");
        assert_eq!(hex(&Frame::request(cmd::GET_FIRMWARE_VERSION, &[]).encode_ble()), "000A0309");
        assert_eq!(hex(&Frame::request(cmd::MODIFY_EQ_V2, &[]).encode_spp()), "FF040000001D0E02");
    }

    #[test]
    fn decodes_firmware() {
        let mut d = SppDecoder::default();
        let f = d.push(&unhex("FF030014000A8309005332375F32303236303831315F76302E322E35"));
        assert_eq!(f.len(), 1);
        assert!(f[0].is_response_to(cmd::GET_FIRMWARE_VERSION));
        let fw = firmware(&f[0]).unwrap();
        assert_eq!(fw.code, "S27");
        assert_eq!(fw.version, "v0.2.5");
    }

    #[test]
    fn decodes_ble_frame() {
        let f = Frame::decode_ble(&unhex("000A8309005332375F32303236303831315F76302E322E35")).unwrap();
        assert!(f.is_response_to(cmd::GET_FIRMWARE_VERSION));
        assert_eq!(firmware(&f).unwrap().code, "S27");
    }

    #[test]
    fn reassembles_split_and_joined_frames() {
        let mut d = SppDecoder::default();
        assert!(d.push(&unhex("FF030002000A83")).is_empty());
        let f = d.push(&unhex("0600640030FF030002000A83070064"));
        assert_eq!(f.len(), 2);
        assert_eq!(battery_percent(&f[0]), Some(100));
        assert_eq!(f[1].id(), cmd::GET_RIGHT_BATTERY);
    }

    #[test]
    fn decodes_values() {
        let mut d = SppDecoder::default();
        let f = d.push(&unhex("FF030002000A83100000"));
        assert_eq!(noise_control(&f[0]), Some(NoiseControl::Off));

        let case = Frame { vendor: 0x0A, command: 0x8323, payload: unhex("004F") };
        assert_eq!(battery_percent(&case), Some(79));

        let anc = Frame { vendor: 0x0A, command: 0x8324, payload: unhex("0011011200130014001600") };
        assert_eq!(active_scene(&anc), Some(0x11));
        let tr = Frame { vendor: 0x0A, command: 0x834C, payload: unhex("0001000201") };
        assert_eq!(active_scene(&tr), Some(2));

        let keys = Frame { vendor: 0x0A, command: 0x83AA, payload: unhex("0001020201030304030508060807070806") };
        let m = key_mapping(&keys).unwrap();
        assert_eq!(m.len(), 8);
        assert_eq!(m[6], (7, 7)); // L long press -> ANC switch
    }

    // Captured from the real Air6 Pro on 2026-12-11.
    #[test]
    fn qtil_commands_and_answers() {
        use super::qtil::*;
        assert_eq!(hex(&request(FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED, &[]).encode_ble()), "001D0A02");
        assert_eq!(command(FEATURE_EARBUD_FIT, TYPE_COMMAND, FIT_SET_TEST), 0x1200);
        assert_eq!(command(FEATURE_EARBUD_FIT, TYPE_NOTIFICATION, FIT_NOTIFY_RESULT), 0x1280);

        let ans = Frame::decode_ble(&unhex("001D0B0201")).unwrap();
        assert!(answers(&ans, FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED));
        assert!(!answers(&ans, FEATURE_MUSIC_PROCESSING, EQ_SELECT));
        assert!(!is_error(&ans));
        assert!(!ans.is_response(), "QTIL answers carry no 0x8000 bit");
        let err = Frame { vendor: VENDOR_QTIL, command: 0x0B82, payload: vec![1] };
        assert!(answers(&err, FEATURE_MUSIC_PROCESSING, EQ_GET_SELECTED) && is_error(&err));

        let feats = supported_features(&unhex("000D010C010901050108070103060207010005"));
        assert!(feats.contains(&(FEATURE_MUSIC_PROCESSING, 1)) && feats.contains(&(FEATURE_EARBUD_FIT, 1)));
        assert_eq!(presets(&unhex("08000102030608093F")), vec![0, 1, 2, 3, 6, 8, 9, 63]);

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

    #[test]
    fn decodes_new_settings() {
        let dolby_on = Frame { vendor: 0x0A, command: 0x8348, payload: unhex("000101") };
        assert_eq!(dolby(&dolby_on), Some(true));
        let vol = Frame { vendor: 0x0A, command: 0x8319, payload: unhex("0023") };
        assert_eq!(percent(&vol), Some(35));
        let lang = Frame { vendor: 0x0A, command: 0x8321, payload: unhex("0003") };
        assert_eq!(voice_language(&lang), Some(3));
    }

    #[test]
    fn flags_destructive_commands() {
        assert!(is_destructive(cmd::RESET));
        assert!(is_destructive(cmd::RESTART));
        assert!(!is_destructive(cmd::GET_LEFT_BATTERY));
        assert_eq!(command_name(0x8306), Some("GET_LEFT_BATTERY"));
    }
}
