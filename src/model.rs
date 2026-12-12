//! SOUNDPEATS models, and where they differ from each other.
//!
//! Any SOUNDPEATS earbuds can be used, also ones this file does not know: the earbuds say
//! themselves which features they have (see `driver`). What cannot be asked is written down
//! here: the chip, which decides a few details of the protocol, and the exceptions of single
//! models. To add a model, add its line to [`MODELS`]; `peats-cli probe` prints what is needed.

use crate::feature::{Level, Switch};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Qualcomm,
    Wuqi,
    Jieli,
    Bluetrum,
    Bes,
    Actions,
    Smartlink,
}

/// Which protocol the earbuds speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// SOUNDPEATS' own commands, the same on every chip (`proto`).
    Soundpeats,
    /// Built by QCY, with QCY's GATT service (`proto::qcy`).
    Qcy,
}

/// `(firmware code, name)` of the known models, by chip. The firmware code is the first part
/// of the version the earbuds report, e.g. `S27` in `S27_20260811_v0.2.5`.
pub const MODELS: &[(Chip, &[(&str, &str)])] = &[
    (
        Chip::Qualcomm,
        &[
            ("S27", "Air6 Pro"),
            ("S32", "Air6 Pro"),
            ("S30", "Aura Nebula"),
            ("S1", "Air5 Pro"),
            ("S2", "Air5 Pro+"),
            ("S5", "H3"),
            ("QCC3091AIR5", "Air5"),
            ("AIR4PRO-BS588R2E", "Air4 Pro"),
            ("AIR4-BS590R2E", "Air4"),
            ("Air3Pro", "Air3 Pro"),
            ("BS390RB", "Air3"),
            ("BS343RB", "TrueAir2"),
            ("QCC3040", "Mini Pro"),
            ("T28", "Sonic"),
            ("T28Pro", "Sonic Pro"),
            ("BT5107", "H1"),
            ("BT5106-3040", "Truengine 3 SE"),
            ("QCC3046FORCEPRO", "Force Pro"),
            ("QCC3040Q30HD", "Q30 HD+"),
            ("QCC3046Q30HD", "Q30 HD+"),
        ],
    ),
    (
        Chip::Bluetrum,
        &[
            ("S6", "POP Clip"),
            ("S24", "POP Clip"),
            ("S19", "POP Clip2"),
            ("S33", "POP Clip2"),
            ("S9", "Arc"),
            ("S11", "AirClip"),
            ("S12", "Q3 Pro"),
            ("S13", "PearlClip Pro"),
            ("BT893XPro", "PearlClip Pro"),
            ("BT893X", "PearlClip"),
            ("S14", "Air6 HS"),
            ("S36", "Air6 Lite"),
            ("S15", "C30"),
            ("S22", "C30"),
            ("S25", "CC3 Pro"),
            ("S31", "CC3 Pro"),
            ("S28", "T3 Pro"),
            ("ZKLXT3PRO", "T3 Pro"),
            ("S29", "GoFree 2s"),
            ("ZKLXAIR5LITE", "Air5 Lite"),
            ("ZKLXBREEZY", "Breezy"),
            ("ZKLXCHASERS", "Chasers"),
            ("ZKLXSPACEPRO", "Space Pro"),
        ],
    ),
    (Chip::Bes, &[("S7", "Clip1")]),
    (
        Chip::Jieli,
        &[
            ("S21", "Cove Pro"),
            ("ECHO7018", "A8"),
            ("JIELILIFE3", "Life3"),
            ("JL6973Clear", "Clear"),
            ("JL6973D8ClearPods", "Clear-Pods"),
            ("JEILIClearDot", "Clear Dot"),
            ("R1292A7018F", "Space"),
            ("JLSPACELITE", "Space Lite"),
            ("TS03WINGS2", "Wings2"),
            ("JLLinkFree", "LinkFree"),
            ("JLChatFree", "ChatFree"),
        ],
    ),
    (
        Chip::Wuqi,
        &[
            ("S8", "Q40 HD"),
            ("S23", "Q40 HD"),
            ("3007AGOFREE", "GoFree"),
            ("7034MXGOFREE", "GoFree"),
            ("WQ7034MXGoFree2", "GoFree 2"),
            ("NEW-WQ7034MXGoFree2", "GoFree 2"),
            ("WUQIGoFree2J", "GoFree 2+"),
            ("BS519W2D", "Air3 Deluxe HS"),
            ("AIR3DELUXEHSW53D", "Air3 Deluxe HS"),
            ("WUQIAIRLITE", "Air4 Lite"),
            ("OPERA03", "Opera03"),
            ("OPERA05", "Opera05"),
            ("WuQiEngine4", "Engine 4"),
            ("WQT7033", "Mini Pro HS"),
            ("WUQIMINIHS", "Mini HS"),
            ("FREELITE", "RunFree Lite"),
            ("WUQIRFLite2", "RunFree Lite2"),
            ("RUNFREEHS", "RunFree HS"),
            ("QCYTS04", "Capsule3 Pro"),
            ("SPTS04", "Capsule3 Pro"),
            ("SPTS04PRO", "Capsule3 Pro+"),
        ],
    ),
    (
        Chip::Actions,
        &[
            ("ATS3019DK12", "CyberGear"),
            ("JULIRUNFREE", "RunFree"),
            ("JULI3025Lite2", "RunFree Lite2"),
            ("JULIATS3025HearFit", "HearFit"),
        ],
    ),
    (Chip::Smartlink, &[("T57", "Life")]),
];

/// Codes of the two Air6 Pro versions.
const AIR6_PRO: &[&str] = &["S27", "S32"];

/// A pair of earbuds: what its Bluetooth name says, and once connected its firmware code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Product name without the brand: the Bluetooth name, or the one from [`MODELS`].
    pub name: String,
    pub code: Option<String>,
    pub chip: Option<Chip>,
    pub family: Family,
}

/// The name without the brand: `SOUNDPEATS Air6 Pro` → `Air6 Pro`. `None` without a brand. A
/// few models announce themselves with a typo in it.
fn without_brand(name: &str) -> Option<&str> {
    // ASCII only, so byte positions are the same in both strings.
    let lower = name.to_ascii_lowercase();
    ["soundpeat", "soundoeat"].iter().find_map(|brand| {
        let rest = &name[lower.find(brand)? + brand.len()..];
        Some(rest.strip_prefix(['s', 'S']).unwrap_or(rest).trim())
    })
}

/// Whether a Bluetooth device of this name is SOUNDPEATS earbuds.
pub fn is_soundpeats(bluetooth_name: &str) -> bool {
    without_brand(bluetooth_name).is_some() || bluetooth_name.eq_ignore_ascii_case("Air3 Deluxe HS")
}

/// Names compare without case, spaces and hyphens (`GoFree 2` and `GoFree2`), but a `+`
/// counts.
fn key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric() || *c == '+').flat_map(char::to_lowercase).collect()
}

fn known() -> impl Iterator<Item = (Chip, &'static str, &'static str)> {
    MODELS.iter().flat_map(|&(chip, models)| models.iter().map(move |&(code, name)| (chip, code, name)))
}

impl Model {
    /// What the Bluetooth name alone tells. It is enough to pick the protocol and the link.
    pub fn from_name(bluetooth_name: &str) -> Model {
        let name = without_brand(bluetooth_name).filter(|n| !n.is_empty()).unwrap_or(bluetooth_name).to_string();
        let k = key(&name);
        let family = if k.contains("capsule3") || key(bluetooth_name).contains("qcy") { Family::Qcy } else { Family::Soundpeats };
        let chip = known().find(|m| key(m.2) == k).map(|m| m.0);
        Model { name, code: None, chip, family }
    }

    /// Takes in the firmware code the earbuds reported, which is more reliable than the name.
    pub fn set_code(&mut self, code: &str) {
        if let Some((chip, ..)) = known().find(|m| m.1.eq_ignore_ascii_case(code)) {
            self.chip = Some(chip);
        }
        self.code = Some(code.to_string());
    }

    fn is(&self, codes: &[&str]) -> bool {
        self.code.as_deref().is_some_and(|c| codes.iter().any(|k| k.eq_ignore_ascii_case(c)))
    }

    pub fn is_qualcomm(&self) -> bool {
        self.chip == Some(Chip::Qualcomm)
    }

    /// Older firmware reports and takes the touch control setting the other way round.
    pub fn touch_inverted(&self) -> bool {
        const PARTS: &[&str] = &[
            "bt5107", "bt5106-3040", "bs519w2d", "bs390rb", "bs343rb", "air3pro", "qcc3040", "wqt7033", "t28", "t57",
            "ats3019dk12", "opera03", "opera05", "hilistening", "freelite", "julirunfree",
        ];
        self.code.as_deref().is_some_and(|c| {
            let c = c.to_ascii_lowercase();
            PARTS.iter().any(|p| c.contains(p))
        })
    }

    /// Some earbuds answer for features they do not really have, or that must not be used.
    pub fn offers(&self, s: Switch) -> bool {
        match s {
            // The H3, for one, answers but does not support it.
            Switch::LeAudio => self.is(&["S1", "S2", "S27", "S30", "S32"]),
            // The Cove Pro does this with an EQ curve instead.
            Switch::DynamicBass => !self.is(&["S21"]),
            _ => true,
        }
    }

    /// The same for numbers.
    pub fn offers_level(&self, l: Level) -> bool {
        match l {
            // The Air6 Pro tells a mode too, but is only meant to switch Dolby on and off.
            Level::DolbyMode => !self.is(AIR6_PRO),
            Level::VoiceLanguage => !self.voice_languages().is_empty(),
            _ => true,
        }
    }

    /// Prompt languages that can be picked. Only where it was tried: changing the language has
    /// left another model (T3 Pro) rebooting over and over.
    pub fn voice_languages(&self) -> &'static [u8] {
        if self.is(&["S27"]) { &[3, 0] } else { &[] }
    }

    /// LDAC and multipoint are one choice: turning one off turns the other on. Elsewhere they
    /// are two settings that can be off together.
    pub fn ldac_or_multipoint(&self) -> bool {
        self.is(AIR6_PRO) || self.is(&["S2", "S5"])
    }

    /// Features that cannot be used while LDAC is on.
    pub fn blocked_by_ldac(&self, s: Switch) -> bool {
        use Switch::*;
        let effects = matches!(s, SpatialAudio | Dolby | MovieMode);
        s == GameMode
            || match self.chip {
                Some(Chip::Jieli) => effects,
                Some(Chip::Bes) => effects || matches!(s, DynamicEq | DynamicBass),
                Some(Chip::Bluetrum) => {
                    effects || s == DynamicBass || (s == DynamicEq && self.is(&["ZKLXAIR5LITE", "ZKLXCHASERS", "S13", "S29"]))
                }
                _ => false,
            }
    }

    /// Changes after which the earbuds restart.
    pub fn restarts_after(&self, s: Switch) -> bool {
        matches!(s, Switch::Multipoint | Switch::Ldac | Switch::LeAudio)
    }

    /// The fit test is a SOUNDPEATS command of its own. Qualcomm models have Qualcomm's test
    /// instead and say so themselves.
    pub fn has_fit_command(&self) -> bool {
        self.is(&["S15", "S22"])
    }

    /// The fit test works with any noise control mode. Elsewhere noise control has to be off.
    pub fn fit_keeps_noise_control(&self) -> bool {
        self.is(AIR6_PRO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_code(code: &str) -> Model {
        let mut m = Model::from_name("SOUNDPEATS Test");
        m.set_code(code);
        m
    }

    #[test]
    fn finds_soundpeats_by_name() {
        for name in ["SOUNDPEATS Air6 Pro", "Soundpeats Mini", "LE-SOUNDPEATS Mini Pro", "SOUNDPEAT GoFree 2s", "Air3 Deluxe HS"] {
            assert!(is_soundpeats(name), "{name}");
        }
        for name in ["BT 5Mouse", "Arc", "WH-1000XM5", "イヤホン", ""] {
            assert!(!is_soundpeats(name), "{name}");
        }
    }

    #[test]
    fn names_lose_the_brand() {
        assert_eq!(Model::from_name("SOUNDPEATS Air6 Pro").name, "Air6 Pro");
        assert_eq!(Model::from_name("LE-SOUNDPEATS Mini Pro").name, "Mini Pro");
        assert_eq!(Model::from_name("SOUNDPEAT GoFree 2s").name, "GoFree 2s");
        assert_eq!(Model::from_name("SOUNDPEATS").name, "SOUNDPEATS");
        // Not ASCII after the brand.
        assert_eq!(Model::from_name("soundpeats　右耳").name, "右耳");
    }

    #[test]
    fn the_name_tells_chip_and_protocol() {
        assert!(Model::from_name("SOUNDPEATS Air6 Pro").is_qualcomm());
        assert_eq!(Model::from_name("SOUNDPEATS Air5 Pro+").chip, Some(Chip::Qualcomm));
        assert_eq!(Model::from_name("SOUNDPEATS GoFree2").chip, Some(Chip::Wuqi));
        assert_eq!(Model::from_name("SOUNDPEATS Something New").chip, None);
        assert_eq!(Model::from_name("SOUNDPEATS Something New").family, Family::Soundpeats);
        for name in ["SOUNDPEATS Capsule3 Pro", "SOUNDPEATS Capsule3 Pro+", "SOUNDPEATS Capsule 3 Pro+", "QCY-APP"] {
            assert_eq!(Model::from_name(name).family, Family::Qcy, "{name}");
        }
        assert_eq!(Model::from_name("SOUNDPEATS CC3 Pro").family, Family::Soundpeats);
    }

    #[test]
    fn the_code_wins_over_the_name() {
        let mut m = Model::from_name("SOUNDPEATS PearlClip Pro");
        m.set_code("S13");
        assert_eq!((m.name.as_str(), m.chip), ("PearlClip Pro", Some(Chip::Bluetrum)));
        // A code nobody listed keeps what the name told.
        let mut m = Model::from_name("SOUNDPEATS Air6 Pro");
        m.set_code("S99");
        assert!(m.is_qualcomm());
    }

    #[test]
    fn codes_are_listed_once() {
        let mut codes: Vec<String> = known().map(|m| m.1.to_lowercase()).collect();
        let n = codes.len();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), n);
    }

    #[test]
    fn old_firmware_inverts_the_touch_setting() {
        for code in ["BS390RB", "Air3Pro", "T28Pro", "OPERA05", "qcc3040Q30HD"] {
            assert!(with_code(code).touch_inverted(), "{code}");
        }
        for code in ["S27", "S28", "AIR4PRO-BS588R2E", "WUQIAIRLITE"] {
            assert!(!with_code(code).touch_inverted(), "{code}");
        }
        assert!(!Model::from_name("SOUNDPEATS Air3").touch_inverted(), "not before the code is known");
    }

    #[test]
    fn ldac_blocks_depend_on_the_chip() {
        use Switch::*;
        let blocked = |code: &str| Switch::ALL.into_iter().filter(|&s| with_code(code).blocked_by_ldac(s)).collect::<Vec<_>>();
        assert_eq!(blocked("S27"), [GameMode]);
        assert_eq!(blocked("S21"), [GameMode, Dolby, SpatialAudio, MovieMode]);
        assert_eq!(blocked("S7"), [GameMode, Dolby, SpatialAudio, MovieMode, DynamicEq, DynamicBass]);
        assert_eq!(blocked("S19"), [GameMode, Dolby, SpatialAudio, MovieMode, DynamicBass]);
        assert_eq!(blocked("S29"), [GameMode, Dolby, SpatialAudio, MovieMode, DynamicEq, DynamicBass]);
    }

    #[test]
    fn only_the_tried_model_offers_prompt_languages() {
        assert_eq!(with_code("S27").voice_languages(), [3, 0]);
        assert!(with_code("ZKLXT3PRO").voice_languages().is_empty());
        assert!(Model::from_name("SOUNDPEATS Air6 Pro").voice_languages().is_empty(), "not before the code is known");
    }
}
