//! Segoe Fluent Icons code points (Microsoft Learn, "Segoe Fluent Icons font").
//! Most also exist in Segoe MDL2 Assets, the Windows 10 icon font.

pub const HOME: &str = "\u{E80F}";
pub const EQUALIZER: &str = "\u{E9E9}";
pub const HEADPHONE: &str = "\u{E7F6}";
pub const EAR: &str = "\u{F270}";
pub const BLUETOOTH: &str = "\u{E702}";
pub const SETTINGS: &str = "\u{E713}";
pub const REPAIR: &str = "\u{E90F}";
pub const INFO: &str = "\u{E946}";
pub const TOUCH: &str = "\u{E815}";
pub const VOLUME: &str = "\u{E767}";
pub const AUDIO: &str = "\u{E8D6}";
pub const REFRESH: &str = "\u{E72C}";
pub const UPDATE: &str = "\u{E895}";
pub const GAME: &str = "\u{E7FC}";
pub const RINGER: &str = "\u{EA8F}";
pub const CANCEL: &str = "\u{E711}";
pub const LANGUAGE: &str = "\u{F2B7}";
pub const DROP: &str = "\u{EB42}";
pub const QUIET: &str = "\u{E708}";
pub const RULER: &str = "\u{ED5E}";
pub const DEVICES: &str = "\u{E772}";
pub const MUSIC_NOTE: &str = "\u{EC4F}";
pub const LINK: &str = "\u{E71B}";
pub const PLAY: &str = "\u{E768}";
pub const MOVIES: &str = "\u{E8B2}";
pub const LIGHTBULB: &str = "\u{EA80}";
pub const POWER: &str = "\u{E7E8}";
pub const LOCK: &str = "\u{E72E}";
pub const COPY: &str = "\u{E8C8}";
pub const MINIMIZE: &str = "\u{E921}";
pub const OPEN_WINDOW: &str = "\u{E8A7}";
pub const CHECK: &str = "\u{E73E}";

/// Battery0 … Battery10.
const BATTERY: [&str; 11] = [
    "\u{E850}", "\u{E851}", "\u{E852}", "\u{E853}", "\u{E854}", "\u{E855}", "\u{E856}", "\u{E857}", "\u{E858}", "\u{E859}",
    "\u{E83F}",
];
pub const BATTERY_UNKNOWN: &str = "\u{E996}";

/// Battery glyph for a level in percent.
pub fn battery(percent: Option<u8>) -> &'static str {
    match percent {
        Some(p) => BATTERY[(usize::from(p.min(100)) + 5) / 10],
        None => BATTERY_UNKNOWN,
    }
}
