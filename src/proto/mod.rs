//! SOUNDPEATS' own protocol: frame format, command ids and value decoding. All models speak it
//! except the ones built by QCY (see [`qcy`]); each answers only for the features it has and
//! stays silent on everything else.
//!
//! Frame: `FF 04 00 <len> | vendor(2) | command(2) | payload[len]`, over the serial port and
//! over Bluetooth LE. Qualcomm models leave out the first four bytes over Bluetooth LE.
//!
//! A response carries `command | 0x8000`; its payload is `[status, value...]`.

pub mod qcy;
pub mod qtil;

use crate::feature::{Fit, Level, NoiseControl, Switch};

pub const SOF: u8 = 0xFF;
/// Version byte of requests. Some earbuds answer with 0x04 too, others with 0x03.
pub const TX_VERSION: u8 = 0x04;
pub const VENDOR_DEFAULT: u16 = 0x000A;
/// Qualcomm's own GAIA v3 vendor id (QTIL). The app uses it for its EQ commands; the earbuds
/// also answer the standard Qualcomm features under it (see [`qtil`]).
pub const VENDOR_QTIL: u16 = 0x001D;
/// Vendor id the app uses for the EQ commands only.
pub const VENDOR_EQ: u16 = VENDOR_QTIL;
pub const RESPONSE_BIT: u16 = 0x8000;
const HEADER: usize = 8;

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

/// Read-only commands that fill the state, the important ones first. The firmware version is
/// asked for separately. Not here, on purpose: `GET_HISTORICAL_CONNECTED_DEVICES` (names and
/// addresses of other people's phones) and `GET_CLASSIC_BLUETOOTH_STATUS` (may do more than
/// read).
pub const QUERIES: &[u16] = &[
    cmd::GET_LEFT_BATTERY,
    cmd::GET_RIGHT_BATTERY,
    cmd::GET_CASE_BATTERY,
    cmd::GET_NOISE_CANCELLATION_MODE,
    cmd::GET_NOISE_CANCELLATION_SCENE,
    cmd::GET_TRANSPARENCY_SCENE_MODE,
    cmd::GET_ANC_ENV_ADAPTIVE_STATUS,
    cmd::GET_GAME_MODE_STATUS,
    cmd::GET_DOLBY_EFFECT_STATUS,
    cmd::GET_SPACE_STATUS,
    cmd::GET_MOVIE_MODE_STATUS,
    cmd::GET_PANORAMIC_SOUND_MODE,
    cmd::GET_DYNAMIC_EQ_STATUS,
    cmd::GET_DYNAMIC_BASS_STATUS,
    cmd::GET_ADAPTIVE_VOLUME_STATUS,
    cmd::GET_HEARING_PROTECTION_STATUS,
    cmd::GET_VOLUME_BALANCE,
    cmd::GET_CUSTOM_OPERATION_MAPPING,
    cmd::GET_TOUCH_DISABLE_STATUS,
    cmd::GET_1TO2_STATUS,
    cmd::GET_LDAC_STATUS,
    cmd::GET_LE_AUDIO_STATUS,
    cmd::GET_IN_EAR_DETECTION_STATUS,
    cmd::GET_FALL_DETECTION_STATUS,
    cmd::GET_AUTO_SHUTDOWN_TIME,
    cmd::GET_PRIVACY_STATUS,
    cmd::GET_LIGHT_EFFECT_STATUS,
    cmd::GET_PROMPT_VOLUME,
    cmd::GET_VOICE_LANGUAGE,
    cmd::GET_WATER_DRAINAGE_STATUS,
    cmd::GET_LEFT_EAR_RING_STATUS,
    cmd::GET_RIGHT_EAR_RING_STATUS,
];

/// Read-only commands the app has no use for, but that help to get to know a model.
pub const EXTRA_QUERIES: &[u16] = &[
    cmd::GET_EARPHONE_COLOR,
    cmd::GET_PERSONALIZED_VOLUME_STATUS,
    cmd::GET_LE_AUDIO_BROADCAST_STATUS,
    cmd::GET_INITIALIZATION_STATUS,
    cmd::GET_PHONE_CODEC,
];

pub const BATTERY_QUERIES: &[u16] = &[cmd::GET_LEFT_BATTERY, cmd::GET_RIGHT_BATTERY, cmd::GET_CASE_BATTERY];

/// `(setting, command that reads it, command that changes it)` for everything that is one
/// byte, 0 or 1. The touch setting means "touch controls off" here.
pub const SWITCHES: &[(Switch, u16, u16)] = &[
    (Switch::GameMode, cmd::GET_GAME_MODE_STATUS, cmd::SET_GAME_MODE),
    (Switch::Dolby, cmd::GET_DOLBY_EFFECT_STATUS, cmd::SET_DOLBY_EFFECT),
    (Switch::SpatialAudio, cmd::GET_SPACE_STATUS, cmd::SET_SPACE_STATUS),
    (Switch::MovieMode, cmd::GET_MOVIE_MODE_STATUS, cmd::SET_MOVIE_MODE),
    (Switch::DynamicEq, cmd::GET_DYNAMIC_EQ_STATUS, cmd::SET_DYNAMIC_EQ),
    (Switch::DynamicBass, cmd::GET_DYNAMIC_BASS_STATUS, cmd::SET_DYNAMIC_BASS),
    (Switch::AdaptiveVolume, cmd::GET_ADAPTIVE_VOLUME_STATUS, cmd::SET_ADAPTIVE_VOLUME),
    (Switch::AdaptiveNoise, cmd::GET_ANC_ENV_ADAPTIVE_STATUS, cmd::SET_ANC_ENV_ADAPTIVE),
    (Switch::Privacy, cmd::GET_PRIVACY_STATUS, cmd::SET_PRIVACY),
    (Switch::WearDetection, cmd::GET_IN_EAR_DETECTION_STATUS, cmd::SET_IN_EAR_DETECTION),
    (Switch::FallDetection, cmd::GET_FALL_DETECTION_STATUS, cmd::SET_FALL_DETECTION),
    (Switch::TouchControls, cmd::GET_TOUCH_DISABLE_STATUS, cmd::SET_TOUCH_DISABLE),
    (Switch::Light, cmd::GET_LIGHT_EFFECT_STATUS, cmd::SET_LIGHT_EFFECT),
    (Switch::Multipoint, cmd::GET_1TO2_STATUS, cmd::SET_1TO2),
    (Switch::Ldac, cmd::GET_LDAC_STATUS, cmd::SET_LDAC),
    (Switch::LeAudio, cmd::GET_LE_AUDIO_STATUS, cmd::SET_LE_AUDIO),
    (Switch::Drainage, cmd::GET_WATER_DRAINAGE_STATUS, cmd::SET_WATER_DRAINAGE),
    (Switch::RingLeft, cmd::GET_LEFT_EAR_RING_STATUS, cmd::SET_LEFT_EAR_RING),
    (Switch::RingRight, cmd::GET_RIGHT_EAR_RING_STATUS, cmd::SET_RIGHT_EAR_RING),
];

/// The same for numbers, with the place of the value in the answer. The mode of Dolby and of
/// spatial audio comes along with their switch.
pub const LEVELS: &[(Level, u16, usize, u16)] = &[
    (Level::PromptVolume, cmd::GET_PROMPT_VOLUME, 1, cmd::SET_PROMPT_VOLUME),
    (Level::VolumeLimit, cmd::GET_HEARING_PROTECTION_STATUS, 1, cmd::SET_HEARING_PROTECTION),
    (Level::Balance, cmd::GET_VOLUME_BALANCE, 1, cmd::SET_VOLUME_BALANCE),
    (Level::AutoPowerOff, cmd::GET_AUTO_SHUTDOWN_TIME, 1, cmd::SET_AUTO_SHUTDOWN_TIME),
    (Level::DolbyMode, cmd::GET_DOLBY_EFFECT_STATUS, 2, cmd::SET_DOLBY_MODEL),
    (Level::SpatialMode, cmd::GET_SPACE_STATUS, 2, cmd::SET_SPACE_MODEL),
    (Level::PanoramicSound, cmd::GET_PANORAMIC_SOUND_MODE, 1, cmd::SET_PANORAMIC_SOUND_MODE),
    (Level::VoiceLanguage, cmd::GET_VOICE_LANGUAGE, 1, cmd::SET_VOICE_LANGUAGE),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub vendor: u16,
    pub command: u16,
    pub payload: Vec<u8>,
}

impl Frame {
    /// A request in SOUNDPEATS' own command set.
    pub fn request(command: u16, payload: &[u8]) -> Self {
        let vendor = match command {
            cmd::MODIFY_EQ_V1 | cmd::MODIFY_EQ_V2 => VENDOR_EQ,
            _ => VENDOR_DEFAULT,
        };
        Frame { vendor, command, payload: payload.to_vec() }
    }

    /// Command id without the response bit.
    pub fn id(&self) -> u16 {
        self.command & !RESPONSE_BIT
    }

    /// Whether the earbuds answer `request` with this. Some firmware forgets the response bit.
    pub fn answers(&self, request: u16) -> bool {
        self.vendor == VENDOR_DEFAULT && self.id() == request
    }

    /// First payload byte of a response; 0 is success.
    pub fn status(&self) -> Option<u8> {
        self.payload.first().copied()
    }

    /// Response payload after the status byte.
    pub fn value(&self) -> &[u8] {
        self.payload.get(1..).unwrap_or(&[])
    }

    /// The whole frame: the serial port, and Bluetooth LE on chips other than Qualcomm's.
    pub fn encode(&self) -> Vec<u8> {
        assert!(self.payload.len() <= 255, "payload too long for one frame");
        let mut v = Vec::with_capacity(HEADER + self.payload.len());
        v.extend_from_slice(&[SOF, TX_VERSION, 0x00, self.payload.len() as u8]);
        v.extend_from_slice(&self.vendor.to_be_bytes());
        v.extend_from_slice(&self.command.to_be_bytes());
        v.extend_from_slice(&self.payload);
        v
    }

    /// Without the first four bytes: Bluetooth LE on Qualcomm models.
    pub fn encode_bare(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(4 + self.payload.len());
        v.extend_from_slice(&self.vendor.to_be_bytes());
        v.extend_from_slice(&self.command.to_be_bytes());
        v.extend_from_slice(&self.payload);
        v
    }

    /// One notification is one bare frame.
    pub fn decode_bare(data: &[u8]) -> Option<Frame> {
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

/// Takes whole frames out of a byte stream (reads may split or join them).
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
}

impl Decoder {
    pub fn push(&mut self, data: &[u8]) -> Vec<Frame> {
        self.buf.extend_from_slice(data);
        std::iter::from_fn(|| self.next()).collect()
    }

    /// Some firmware announces a byte or two more than it sends. Call this when nothing came
    /// for a while: it gives up such a frame.
    pub fn flush(&mut self) -> Option<Frame> {
        let have = self.buf.len();
        (have >= HEADER && self.announced().saturating_sub(have) <= 2).then(|| self.take(have))
    }

    /// Length of the frame at the start of the buffer, as its header says.
    fn announced(&self) -> usize {
        // Bit 0 of the flags: a checksum byte follows.
        HEADER + self.buf[3] as usize + usize::from(self.buf[2] & 1 != 0)
    }

    fn next(&mut self) -> Option<Frame> {
        let start = (0..self.buf.len()).find(|&i| could_be_header(&self.buf[i..])).unwrap_or(self.buf.len());
        self.buf.drain(..start);
        if self.buf.len() < HEADER {
            return None;
        }
        let end = self.announced();
        let complete = self.buf.len() >= end;
        // Where the length was too large, the next frame starts early.
        let from = if complete { HEADER.max(end - 2) } else { HEADER };
        let to = if complete { end } else { usize::MAX }.min(self.buf.len().saturating_sub(5));
        match (from..to).find(|&i| could_be_header(&self.buf[i..])) {
            Some(next) => Some(self.take(next)),
            None => complete.then(|| self.take(end)),
        }
    }

    fn take(&mut self, end: usize) -> Frame {
        let len = (self.buf[3] as usize).min(end - HEADER);
        let f: Vec<u8> = self.buf.drain(..end).collect();
        Frame {
            vendor: u16::from_be_bytes([f[4], f[5]]),
            command: u16::from_be_bytes([f[6], f[7]]),
            payload: f[HEADER..HEADER + len].to_vec(),
        }
    }
}

/// Whether a frame may start here, as far as the bytes are there.
fn could_be_header(b: &[u8]) -> bool {
    let vendor = |v: u8| v == VENDOR_DEFAULT as u8 || v == VENDOR_QTIL as u8;
    b[0] == SOF
        && b.get(1).is_none_or(|v| (1..=4).contains(v))
        && b.get(2).is_none_or(|&flags| flags <= 1)
        && b.get(4).is_none_or(|&v| v == 0)
        && b.get(5).is_none_or(|&v| vendor(v))
}

// ---------------------------------------------------------------------------------------------
// Values

/// Codes of the noise control modes.
const NOISE_CONTROL: &[(u8, NoiseControl)] = &[
    (0, NoiseControl::Off),
    (1, NoiseControl::Anc),
    (2, NoiseControl::Transparency),
    (3, NoiseControl::Adaptive),
    (4, NoiseControl::Weak),
];

pub fn noise_control_code(mode: NoiseControl) -> u8 {
    NOISE_CONTROL.iter().find(|m| m.1 == mode).expect("every mode has a code").0
}

pub fn noise_control(f: &Frame) -> Option<NoiseControl> {
    let code = f.value().first()?;
    NOISE_CONTROL.iter().find(|m| m.0 == *code).map(|m| m.1)
}

/// Battery percentage from a left/right/case battery response. Earbuds send values above 100
/// for what they do not know, and the case battery only counts when the payload is 2 bytes
/// long.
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

/// Texts and lists start with a status byte on some models only. It is 0, which neither of
/// them starts with.
fn without_status(p: &[u8]) -> &[u8] {
    match p.first() {
        Some(0) => &p[1..],
        _ => p,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Firmware {
    /// Model code, e.g. `S27` (see `model`).
    pub code: String,
    pub version: String,
    pub raw: String,
}

impl Firmware {
    /// `S27_20260811_v0.2.5` -> code `S27`, version `v0.2.5`.
    pub fn parse(text: &[u8]) -> Option<Firmware> {
        let raw = String::from_utf8_lossy(text).trim_end_matches(['\0', ' ']).to_string();
        let code = raw.split('_').next().filter(|c| !c.is_empty())?.to_string();
        let version = raw.split('_').next_back()?.to_string();
        Some(Firmware { code, version, raw })
    }
}

pub fn firmware(f: &Frame) -> Option<Firmware> {
    Firmware::parse(without_status(&f.payload))
}

/// ANC / transparency scenes: `(scene id, active)` pairs.
pub fn scenes(f: &Frame) -> Option<Vec<(u8, bool)>> {
    let p = without_status(&f.payload);
    if !p.len().is_multiple_of(2) {
        return None;
    }
    Some(p.chunks(2).map(|c| (c[0], c[1] == 1)).collect())
}

pub fn active_scene(f: &Frame) -> Option<u8> {
    scenes(f)?.into_iter().find(|&(_, on)| on).map(|(id, _)| id)
}

/// Touch mapping: `(gesture, action)` pairs.
pub fn key_mapping(f: &Frame) -> Option<Vec<(u8, u8)>> {
    let p = without_status(&f.payload);
    if !p.len().is_multiple_of(2) {
        return None;
    }
    Some(p.chunks(2).map(|c| (c[0], c[1])).collect())
}

/// Result of SOUNDPEATS' own fit test: `[status, left, _, right]`.
pub fn fit_result(f: &Frame) -> Option<(Fit, Fit)> {
    match f.payload[..] {
        [_, left, _, right, ..] => Some((Fit::from_code(left), Fit::from_code(right))),
        _ => None,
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

    fn answer(command: u16, payload: &str) -> Frame {
        Frame { vendor: VENDOR_DEFAULT, command: command | RESPONSE_BIT, payload: unhex(payload) }
    }

    // Frames below were captured from a real Air6 Pro (2026-12-10) unless another model is
    // named.

    #[test]
    fn encodes_requests() {
        assert_eq!(hex(&Frame::request(cmd::GET_FIRMWARE_VERSION, &[]).encode()), "FF040000000A0309");
        assert_eq!(hex(&Frame::request(cmd::SET_NOISE_CANCELLATION_MODE, &[1]).encode()), "FF040001000A031101");
        assert_eq!(hex(&Frame::request(cmd::GET_FIRMWARE_VERSION, &[]).encode_bare()), "000A0309");
        assert_eq!(hex(&Frame::request(cmd::MODIFY_EQ_V2, &[]).encode()), "FF040000001D0E02");
    }

    #[test]
    fn decodes_firmware() {
        let mut d = Decoder::default();
        let f = d.push(&unhex("FF030014000A8309005332375F32303236303831315F76302E322E35"));
        assert_eq!(f.len(), 1);
        assert!(f[0].answers(cmd::GET_FIRMWARE_VERSION));
        let fw = firmware(&f[0]).unwrap();
        assert_eq!((fw.code.as_str(), fw.version.as_str()), ("S27", "v0.2.5"));

        let f = Frame::decode_bare(&unhex("000A8309005332375F32303236303831315F76302E322E35")).unwrap();
        assert!(f.answers(cmd::GET_FIRMWARE_VERSION));
        assert_eq!(firmware(&f).unwrap().code, "S27");

        // The C30 sends no status byte. Padding is not part of the version.
        let f = answer(cmd::GET_FIRMWARE_VERSION, "5332325F32303235313230395F76302E372E35");
        assert_eq!(firmware(&f).unwrap().code, "S22");
        let f = answer(cmd::GET_FIRMWARE_VERSION, "0053355F32303235303630355F56302E342E390000");
        assert_eq!(firmware(&f).unwrap().version, "V0.4.9");
        assert_eq!(firmware(&answer(cmd::GET_FIRMWARE_VERSION, "00")), None);
    }

    #[test]
    fn reassembles_split_and_joined_frames() {
        let mut d = Decoder::default();
        assert!(d.push(&unhex("FF030002000A83")).is_empty());
        let f = d.push(&unhex("0600640030FF030002000A83070064"));
        assert_eq!(f.len(), 2);
        assert_eq!(battery_percent(&f[0]), Some(100));
        assert_eq!(f[1].id(), cmd::GET_RIGHT_BATTERY);
        // 0xFF inside a payload is not the start of a frame.
        let f = d.push(&unhex("FF040002000A830700FFFF040002000A83230019"));
        assert_eq!(f.iter().map(Frame::id).collect::<Vec<_>>(), [cmd::GET_RIGHT_BATTERY, cmd::GET_CASE_BATTERY]);
        assert_eq!(battery_percent(&f[0]), None);
    }

    #[test]
    fn copes_with_a_length_that_is_too_large() {
        // One byte too many announced, then the next frame.
        let mut d = Decoder::default();
        let f = d.push(&unhex("FF040003000A830E0001FF040002000A83140001"));
        assert_eq!(f.len(), 2);
        assert_eq!(switch_state(&f[0]), Some(true));
        assert_eq!(f[1].id(), cmd::GET_1TO2_STATUS);
        // Nothing after it: handed out once it is clear that nothing more comes.
        assert!(d.push(&unhex("FF040004000A830E0001")).is_empty());
        assert_eq!(switch_state(&d.flush().unwrap()), Some(true));
        assert!(d.flush().is_none());
        // A frame that is really incomplete is kept.
        assert!(d.push(&unhex("FF030014000A830900533237")).is_empty());
        assert!(d.flush().is_none());
        assert_eq!(d.push(&unhex("5F32303236303831315F76302E322E35")).len(), 1);
    }

    #[test]
    fn decodes_values() {
        assert_eq!(noise_control(&answer(cmd::GET_NOISE_CANCELLATION_MODE, "0000")), Some(NoiseControl::Off));
        assert_eq!(noise_control(&answer(cmd::GET_NOISE_CANCELLATION_MODE, "0009")), None);
        assert_eq!(battery_percent(&answer(cmd::GET_CASE_BATTERY, "004F")), Some(79));

        let anc = answer(cmd::GET_NOISE_CANCELLATION_SCENE, "0011011200130014001600");
        assert_eq!(active_scene(&anc), Some(0x11));
        // The C30, without a status byte.
        let anc = answer(cmd::GET_NOISE_CANCELLATION_SCENE, "1200130014001101");
        assert_eq!(scenes(&anc).unwrap(), [(0x12, false), (0x13, false), (0x14, false), (0x11, true)]);
        assert_eq!(active_scene(&answer(cmd::GET_TRANSPARENCY_SCENE_MODE, "0001000201")), Some(2));

        let keys = answer(cmd::GET_CUSTOM_OPERATION_MAPPING, "0001020201030304030508060807070806");
        let m = key_mapping(&keys).unwrap();
        assert_eq!(m.len(), 8);
        assert_eq!(m[6], (7, 7)); // L long press -> ANC switch
        // The Clip1 has four gestures and sends no status byte.
        let keys = answer(cmd::GET_CUSTOM_OPERATION_MAPPING, "0304040305050606");
        assert_eq!(key_mapping(&keys).unwrap(), [(3, 4), (4, 3), (5, 5), (6, 6)]);
    }

    #[test]
    fn an_answer_without_a_value_is_no_value() {
        // The POP Clip2 answers like this for the touch setting, which it does not have.
        assert_eq!(switch_state(&answer(cmd::GET_TOUCH_DISABLE_STATUS, "00")), None);
    }

    #[test]
    fn fit_test_results() {
        assert_eq!(fit_result(&answer(cmd::FIT_STATUS, "00010002")), Some((Fit::Good, Fit::Bad)));
        assert_eq!(fit_result(&answer(cmd::FIT_STATUS, "0001")), None);
    }

    #[test]
    fn every_setting_is_listed_once() {
        for s in Switch::ALL {
            assert_eq!(SWITCHES.iter().filter(|e| e.0 == s).count(), 1, "{s:?}");
        }
        for l in Level::ALL {
            assert_eq!(LEVELS.iter().filter(|e| e.0 == l).count(), 1, "{l:?}");
        }
        for id in SWITCHES.iter().map(|e| e.1).chain(LEVELS.iter().map(|e| e.1)) {
            assert!(QUERIES.contains(&id), "{:?} is never read", command_name(id));
        }
    }

    #[test]
    fn flags_destructive_commands() {
        assert!(is_destructive(cmd::RESET));
        assert!(is_destructive(cmd::RESTART));
        assert!(!is_destructive(cmd::GET_LEFT_BATTERY));
        assert_eq!(command_name(0x8306), Some("GET_LEFT_BATTERY"));
        for &id in QUERIES.iter().chain(EXTRA_QUERIES) {
            assert!(command_name(id).is_some_and(|n| n.starts_with("GET_")), "{id}");
            assert!(![cmd::GET_HISTORICAL_CONNECTED_DEVICES, cmd::GET_CLASSIC_BLUETOOTH_STATUS].contains(&id));
        }
    }
}
