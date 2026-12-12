//! What SOUNDPEATS earbuds can do, whatever their model and protocol. A model has some of
//! these; which ones is found out by asking the earbuds (see `driver`).

/// On/off settings, and things that run until they are stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Switch {
    GameMode,
    Dolby,
    SpatialAudio,
    MovieMode,
    DynamicEq,
    DynamicBass,
    /// Volume that follows the noise around.
    AdaptiveVolume,
    /// Noise cancelling that follows the noise around.
    AdaptiveNoise,
    /// Less sound leaking out (open earbuds).
    Privacy,
    WearDetection,
    FallDetection,
    /// The touch controls work.
    TouchControls,
    Light,
    Multipoint,
    Ldac,
    LeAudio,
    /// Push water out with sound.
    Drainage,
    /// Find the earbuds: let one ring.
    RingLeft,
    RingRight,
}

impl Switch {
    pub const ALL: [Switch; 19] = [
        Switch::GameMode,
        Switch::Dolby,
        Switch::SpatialAudio,
        Switch::MovieMode,
        Switch::DynamicEq,
        Switch::DynamicBass,
        Switch::AdaptiveVolume,
        Switch::AdaptiveNoise,
        Switch::Privacy,
        Switch::WearDetection,
        Switch::FallDetection,
        Switch::TouchControls,
        Switch::Light,
        Switch::Multipoint,
        Switch::Ldac,
        Switch::LeAudio,
        Switch::Drainage,
        Switch::RingLeft,
        Switch::RingRight,
    ];
}

/// Changes to the sound. They can push each other out: which ones go together depends on the
/// model, so after changing one all of them are read again.
pub const EFFECTS: &[Switch] = &[
    Switch::GameMode,
    Switch::Dolby,
    Switch::SpatialAudio,
    Switch::MovieMode,
    Switch::DynamicEq,
    Switch::DynamicBass,
    Switch::AdaptiveVolume,
    Switch::Privacy,
];

/// Things that run until they are stopped, or stop by themselves after a while.
pub const RUNNING: &[Switch] = &[Switch::Drainage, Switch::RingLeft, Switch::RingRight];

/// Settings with a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Volume of the prompt tones, in percent.
    PromptVolume,
    /// Loudest the earbuds will play, 50 to 100 percent.
    VolumeLimit,
    /// Balance between left (0) and right (100); 50 is the centre.
    Balance,
    /// Minutes until unused earbuds switch off, one of [`AUTO_POWER_OFF`]; 0 is never.
    AutoPowerOff,
    /// One of [`SOUND_MODES`], while Dolby is on.
    DolbyMode,
    /// One of [`SOUND_MODES`], while spatial audio is on.
    SpatialMode,
    /// 0 off, or one of [`SOUND_MODES`].
    PanoramicSound,
    /// A code of [`VOICE_LANGUAGES`].
    VoiceLanguage,
}

impl Level {
    pub const ALL: [Level; 8] = [
        Level::PromptVolume,
        Level::VolumeLimit,
        Level::Balance,
        Level::AutoPowerOff,
        Level::DolbyMode,
        Level::SpatialMode,
        Level::PanoramicSound,
        Level::VoiceLanguage,
    ];

    /// Whether `value` makes sense for this setting. Earbuds also send other values, e.g. 0
    /// for the mode of an effect that is off.
    pub fn accepts(self, value: u8) -> bool {
        match self {
            Level::PromptVolume | Level::Balance => value <= 100,
            Level::VolumeLimit => (50..=100).contains(&value),
            Level::AutoPowerOff => AUTO_POWER_OFF.contains(&value),
            Level::DolbyMode | Level::SpatialMode => SOUND_MODES.contains(&value),
            Level::PanoramicSound => value == 0 || SOUND_MODES.contains(&value),
            Level::VoiceLanguage => VOICE_LANGUAGES.iter().any(|l| l.0 == value),
        }
    }
}

/// Choices for [`Level::AutoPowerOff`], in minutes.
pub const AUTO_POWER_OFF: &[u8] = &[0, 5, 10, 30, 60, 120];

pub const MODE_MUSIC: u8 = 1;
pub const MODE_MOVIE: u8 = 2;
/// Modes of Dolby, spatial audio and panoramic sound.
pub const SOUND_MODES: &[u8] = &[MODE_MUSIC, MODE_MOVIE];

/// Languages of the spoken prompts.
pub const VOICE_LANGUAGES: &[(u8, &str)] = &[
    (0, "English"),
    (1, "Chinese"),
    (2, "German"),
    (3, "Japanese"),
    (4, "French"),
    (5, "Spanish"),
    (6, "Italian"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseControl {
    Off,
    Anc,
    Transparency,
    /// Noise cancelling that adapts by itself, as a mode of its own.
    Adaptive,
    /// Weak noise cancelling, as a mode of its own.
    Weak,
}

impl NoiseControl {
    /// The modes every model with noise control offers. The other two are only known from the
    /// protocol, so they are shown when earbuds report them, but never offered.
    pub const COMMON: [NoiseControl; 3] = [NoiseControl::Off, NoiseControl::Anc, NoiseControl::Transparency];
}

/// Result of a fit test for one earbud.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Good,
    Bad,
    Failed,
    Unknown(u8),
}

impl Fit {
    pub fn from_code(code: u8) -> Fit {
        match code {
            1 => Fit::Good,
            2 => Fit::Bad,
            3 => Fit::Failed,
            c => Fit::Unknown(c),
        }
    }
}

/// One user setting and its new value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Setting {
    NoiseControl(NoiseControl),
    AncScene(u8),
    TransparencyScene(u8),
    Switch(Switch, bool),
    Level(Level, u8),
    /// `(gesture, action)`, see [`gesture_name`] and [`action_name`].
    KeyMapping(u8, u8),
    /// EQ preset stored in the earbuds (see `proto::qtil`).
    EqPreset(u8),
    /// One band of the user EQ: `(band index, gain in dB)`.
    EqGain(u8, f32),
}

/// Touch gestures. Odd codes are the left earbud, even codes the right one.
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

/// Touch actions ([`ACTION_NONE`] leaves a gesture without one).
pub const ACTION_NONE: u8 = 0;
pub const ACTION_GAME_MODE: u8 = 4;
pub const ACTION_NOISE_CONTROL: u8 = 7;
/// The actions a gesture can be given.
pub const ACTIONS: std::ops::RangeInclusive<u8> = 1..=8;

pub fn action_name(code: u8) -> &'static str {
    match code {
        ACTION_NONE => "nothing",
        1 => "volume up",
        2 => "volume down",
        3 => "play/pause",
        ACTION_GAME_MODE => "game mode",
        5 => "previous track",
        6 => "next track",
        ACTION_NOISE_CONTROL => "ANC switch",
        8 => "voice assistant",
        _ => "?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_in_declaration_order() {
        // DeviceState indexes its tables with `as usize`.
        for (i, s) in Switch::ALL.iter().enumerate() {
            assert_eq!(*s as usize, i, "{s:?}");
        }
        for (i, l) in Level::ALL.iter().enumerate() {
            assert_eq!(*l as usize, i, "{l:?}");
        }
    }

    #[test]
    fn levels_check_their_range() {
        assert!(Level::VolumeLimit.accepts(50) && !Level::VolumeLimit.accepts(49));
        assert!(Level::AutoPowerOff.accepts(0) && !Level::AutoPowerOff.accepts(7));
        assert!(Level::DolbyMode.accepts(MODE_MOVIE) && !Level::DolbyMode.accepts(0));
        assert!(Level::PanoramicSound.accepts(0) && !Level::PanoramicSound.accepts(3));
        assert!(!Level::VoiceLanguage.accepts(7));
    }
}
