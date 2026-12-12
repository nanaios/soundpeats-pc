//! Simulated earbuds: they answer like real ones, so drivers, controller and GUI can be tried
//! with models nobody here owns (tests, `peats-cli --sim`, `SOUNDPEATS_DEMO`).
//!
//! The answers are the ones real earbuds gave: the Air6 Pro's were read here, the others come
//! from what their owners published.

use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::device::Device;
use crate::driver::{Connector, Earbuds, OpenGatt};
use crate::link::{Gatt, Link, LinkChoice, LinkKind, Timing};
use crate::model::Model;
use crate::proto::qcy::{self, item};
use crate::proto::{Decoder, Frame, LEVELS, RESPONSE_BIT, SWITCHES, VENDOR_DEFAULT, cmd, qtil};
use crate::{Result, Trace, err, trace_to_stderr};

/// `(command, payload)`; the texts are hex.
type Answers = &'static [(u16, &'static str)];

pub struct SimModel {
    /// Bluetooth name.
    pub name: &'static str,
    firmware: &'static str,
    /// The payloads of texts and lists start with a status byte.
    status: bool,
    answers: Answers,
    /// Qualcomm GAIA v3 features.
    gaia: &'static [u8],
}

/// What nearly all models answer alike.
const COMMON: Answers = &[
    (cmd::GET_GAME_MODE_STATUS, "0000"),
    (cmd::GET_1TO2_STATUS, "0001"),
    (cmd::GET_TOUCH_DISABLE_STATUS, "0000"),
    (cmd::GET_VOICE_LANGUAGE, "0000"),
    (cmd::GET_CUSTOM_OPERATION_MAPPING, "01020201030304030504060807070806"),
];

pub const MODELS: &[SimModel] = &[
    SimModel {
        name: "SOUNDPEATS Air6 Pro",
        firmware: "S27_20260811_v0.2.5",
        status: true,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "0050"),
            (cmd::GET_RIGHT_BATTERY, "005A"),
            (cmd::GET_CASE_BATTERY, "0023"),
            (cmd::GET_NOISE_CANCELLATION_MODE, "0001"),
            (cmd::GET_NOISE_CANCELLATION_SCENE, "11011200130014001600"),
            (cmd::GET_TRANSPARENCY_SCENE_MODE, "01000201"),
            (cmd::GET_DOLBY_EFFECT_STATUS, "000101"),
            (cmd::GET_IN_EAR_DETECTION_STATUS, "0001"),
            (cmd::GET_LDAC_STATUS, "0000"),
            (cmd::GET_LE_AUDIO_STATUS, "0000"),
            (cmd::GET_PROMPT_VOLUME, "0023"),
            (cmd::GET_WATER_DRAINAGE_STATUS, "0000"),
            (cmd::GET_HEARING_PROTECTION_STATUS, "0064"),
            (cmd::GET_VOLUME_BALANCE, "0032"),
            (cmd::GET_AUTO_SHUTDOWN_TIME, "0000"),
            (cmd::GET_EARPHONE_COLOR, "0000"),
            (cmd::GET_LEFT_EAR_RING_STATUS, "0000"),
            (cmd::GET_RIGHT_EAR_RING_STATUS, "0000"),
            (cmd::GET_INITIALIZATION_STATUS, "0000"),
        ],
        gaia: &[0x0D, 1, 0x0C, 1, 0x09, 1, 0x05, 1, 0x08, 7, 0x01, 3, 0x06, 2, 0x07, 1, 0x00, 5],
    },
    // Answers for LE Audio, which it does not have.
    SimModel {
        name: "SOUNDPEATS H3",
        firmware: "S5_20250605_V0.4.9",
        status: true,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "0064"),
            (cmd::GET_RIGHT_BATTERY, "0064"),
            (cmd::GET_CASE_BATTERY, "005F"),
            (cmd::GET_NOISE_CANCELLATION_MODE, "0002"),
            (cmd::GET_NOISE_CANCELLATION_SCENE, "1100120113001400"),
            (cmd::GET_TRANSPARENCY_SCENE_MODE, "01000201"),
            (cmd::GET_1TO2_STATUS, "0000"),
            (cmd::GET_LDAC_STATUS, "0001"),
            (cmd::GET_LE_AUDIO_STATUS, "0000"),
            (cmd::GET_PROMPT_VOLUME, "0032"),
            (cmd::GET_LEFT_EAR_RING_STATUS, "0000"),
            (cmd::GET_RIGHT_EAR_RING_STATUS, "0000"),
        ],
        gaia: &[0x00, 5, 0x01, 3, 0x05, 1, 0x06, 2, 0x07, 1, 0x08, 7, 0x09, 1, 0x0C, 1, 0x0D, 1],
    },
    SimModel {
        name: "SOUNDPEATS C30",
        firmware: "S22_20251209_v0.7.5",
        status: false,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "005A"),
            (cmd::GET_RIGHT_BATTERY, "005A"),
            (cmd::GET_CASE_BATTERY, "0064"),
            (cmd::GET_NOISE_CANCELLATION_MODE, "0001"),
            (cmd::GET_NOISE_CANCELLATION_SCENE, "1200130014001101"),
            (cmd::GET_ANC_ENV_ADAPTIVE_STATUS, "0000"),
            (cmd::GET_MOVIE_MODE_STATUS, "0000"),
            (cmd::GET_LDAC_STATUS, "0000"),
            (cmd::GET_PROMPT_VOLUME, "002D"),
            (cmd::GET_WATER_DRAINAGE_STATUS, "0000"),
            (cmd::GET_LEFT_EAR_RING_STATUS, "0000"),
            (cmd::GET_RIGHT_EAR_RING_STATUS, "0000"),
        ],
        gaia: &[],
    },
    // Open earbuds without noise control. Its answer about touch has no value.
    SimModel {
        name: "SOUNDPEATS POP Clip2",
        firmware: "S19_20260713_v0.2.9",
        status: false,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "005A"),
            (cmd::GET_RIGHT_BATTERY, "005A"),
            (cmd::GET_CASE_BATTERY, "0064"),
            (cmd::GET_TOUCH_DISABLE_STATUS, "00"),
            (cmd::GET_LDAC_STATUS, "0000"),
            (cmd::GET_DYNAMIC_EQ_STATUS, "0001"),
            (cmd::GET_MOVIE_MODE_STATUS, "0000"),
            (cmd::GET_SPACE_STATUS, "000102"),
            (cmd::GET_ADAPTIVE_VOLUME_STATUS, "0000"),
            (cmd::GET_PRIVACY_STATUS, "0000"),
            (cmd::GET_AUTO_SHUTDOWN_TIME, "0000"),
            (cmd::GET_PROMPT_VOLUME, "0028"),
            (cmd::GET_WATER_DRAINAGE_STATUS, "0000"),
            (cmd::GET_LEFT_EAR_RING_STATUS, "0000"),
            (cmd::GET_RIGHT_EAR_RING_STATUS, "0000"),
            (cmd::GET_INITIALIZATION_STATUS, "0000"),
            (cmd::GET_PHONE_CODEC, "0004"),
        ],
        gaia: &[],
    },
    // Four gestures only.
    SimModel {
        name: "SOUNDPEATS Clip1",
        firmware: "S7_20251104_v0.0.26",
        status: false,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "0064"),
            (cmd::GET_RIGHT_BATTERY, "0064"),
            (cmd::GET_CASE_BATTERY, "0050"),
            (cmd::GET_LDAC_STATUS, "0000"),
            (cmd::GET_IN_EAR_DETECTION_STATUS, "0001"),
            (cmd::GET_CUSTOM_OPERATION_MAPPING, "0304040305050606"),
            (cmd::GET_DYNAMIC_EQ_STATUS, "0001"),
            (cmd::GET_DOLBY_EFFECT_STATUS, "0000"),
            (cmd::GET_FALL_DETECTION_STATUS, "0000"),
            (cmd::GET_PROMPT_VOLUME, "001E"),
            (cmd::GET_WATER_DRAINAGE_STATUS, "0000"),
            (cmd::GET_LEFT_EAR_RING_STATUS, "0000"),
            (cmd::GET_RIGHT_EAR_RING_STATUS, "0000"),
            (cmd::GET_EARPHONE_COLOR, "0008"),
        ],
        gaia: &[],
    },
    // The right earbud was away. Cannot ring.
    SimModel {
        name: "SOUNDPEATS T3 Pro",
        firmware: "ZKLXT3PRO_20250428_v0.0.31",
        status: false,
        answers: &[
            (cmd::GET_LEFT_BATTERY, "0050"),
            (cmd::GET_RIGHT_BATTERY, "00FF"),
            (cmd::GET_CASE_BATTERY, "0019"),
            (cmd::GET_NOISE_CANCELLATION_MODE, "0000"),
            (cmd::GET_DYNAMIC_EQ_STATUS, "0000"),
            (cmd::GET_MOVIE_MODE_STATUS, "0000"),
            (cmd::GET_PANORAMIC_SOUND_MODE, "0000"),
            (cmd::GET_LIGHT_EFFECT_STATUS, "0001"),
            (cmd::GET_PROMPT_VOLUME, "0019"),
        ],
        gaia: &[],
    },
    // Speaks QCY's protocol: see `SimGatt`.
    SimModel { name: "SOUNDPEATS Capsule3 Pro", firmware: "SPTS04_20221202_V62", status: false, answers: &[], gaia: &[] },
];

/// Finds a simulated model by a part of its name, ignoring case and spaces.
pub fn find(name: &str) -> Option<&'static SimModel> {
    let key = |s: &str| s.to_lowercase().replace([' ', '-'], "");
    MODELS.iter().find(|m| key(m.name).contains(&key(name)))
}

/// What the earbuds remember, also across connections.
struct Memory {
    answers: BTreeMap<u16, Vec<u8>>,
    /// QCY models: characteristics and items.
    values: BTreeMap<u16, Vec<u8>>,
    items: BTreeMap<u8, u8>,
    gaia: Vec<u8>,
    eq_selected: u8,
    eq_bands: Vec<u8>,
    /// Commands received, oldest first (for tests).
    received: VecDeque<Frame>,
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

impl Memory {
    fn new(m: &SimModel) -> Memory {
        let text = |t: &[u8]| if m.status { [&[0], t].concat() } else { t.to_vec() };
        let mut answers = BTreeMap::new();
        if !m.answers.is_empty() {
            answers.insert(cmd::GET_FIRMWARE_VERSION, text(m.firmware.as_bytes()));
            for &(id, payload) in COMMON.iter().chain(m.answers) {
                let list =
                    matches!(id, cmd::GET_NOISE_CANCELLATION_SCENE | cmd::GET_TRANSPARENCY_SCENE_MODE | cmd::GET_CUSTOM_OPERATION_MAPPING);
                answers.insert(id, if list { text(&unhex(payload)) } else { unhex(payload) });
            }
        }
        let mut eq_bands = Vec::new();
        for (hz, gain) in [(120u16, 180i16), (500, 90), (1500, -60), (5000, 120), (12000, 270)] {
            eq_bands.extend_from_slice(&hz.to_be_bytes());
            eq_bands.extend_from_slice(&[0x0B, 0x33, 13]);
            eq_bands.extend_from_slice(&gain.to_be_bytes());
        }
        Memory {
            answers,
            values: BTreeMap::from([
                (qcy::VERSION, m.firmware.as_bytes().to_vec()),
                (qcy::BATTERY, vec![0x63, 0x64, 0x28]),
                (qcy::GESTURES, vec![1, 6, 2, 5, 3, 1, 4, 1, 5, 7, 6, 4, 7, 0, 8, 0, 9, 11, 10, 3]),
                (qcy::PROMPT_LANGUAGE, b"WQ00".to_vec()),
            ]),
            items: BTreeMap::from([
                (item::NOISE_CONTROL, 0x02),
                (item::GAME_MODE, 2),
                (item::TOUCH_OFF, 2),
                (item::LDAC, 0),
                (item::MULTIPOINT, 1),
            ]),
            gaia: m.gaia.to_vec(),
            eq_selected: qtil::PRESET_USER,
            eq_bands,
            received: VecDeque::new(),
        }
    }

    /// Takes in one command; returns the answers and whether the earbuds restart now.
    fn take(&mut self, f: Frame) -> (Vec<Frame>, bool) {
        self.received.push_back(f.clone());
        if f.vendor != VENDOR_DEFAULT {
            return (self.take_qtil(&f), false);
        }
        let answer = |id: u16, payload: Vec<u8>| Frame { vendor: VENDOR_DEFAULT, command: id | RESPONSE_BIT, payload };
        if let ([], Some(p)) = (&f.payload[..], self.answers.get(&f.command)) {
            return (vec![answer(f.command, p.clone())], false);
        }
        let Some(&value) = f.payload.first() else { return (Vec::new(), false) };
        if f.command == cmd::FIT_STATUS && value == 1 {
            return (vec![answer(f.command, vec![0, 1, 0, 1])], false);
        }
        // Lists of pairs: scenes have one active entry, gestures get a new action.
        let pairs = |p: &mut Vec<u8>, change: &dyn Fn(&mut [u8])| {
            let start = p.len() % 2;
            p[start..].as_chunks_mut::<2>().0.iter_mut().for_each(|c| change(c));
        };
        for (set, get) in [
            (cmd::SET_NOISE_CANCELLATION_SCENE, cmd::GET_NOISE_CANCELLATION_SCENE),
            (cmd::SET_TRANSPARENCY_SCENE_MODE, cmd::GET_TRANSPARENCY_SCENE_MODE),
        ] {
            if let (true, Some(p)) = (f.command == set, self.answers.get_mut(&get)) {
                pairs(p, &|c| c[1] = (c[0] == value).into());
            }
        }
        if let (cmd::SET_CUSTOM_OPERATION_MAPPING, &[gesture, action], Some(p)) =
            (f.command, &f.payload[..], self.answers.get_mut(&cmd::GET_CUSTOM_OPERATION_MAPPING))
        {
            pairs(p, &|c| {
                if c[0] == gesture {
                    c[1] = action
                }
            });
        }
        let noise = (cmd::SET_NOISE_CANCELLATION_MODE, cmd::GET_NOISE_CANCELLATION_MODE, 1);
        let switches = SWITCHES.iter().map(|&(_, get, set)| (set, get, 1));
        let levels = LEVELS.iter().map(|&(_, get, at, set)| (set, get, at));
        for (set, get, at) in std::iter::once(noise).chain(switches).chain(levels) {
            if set == f.command
                && let Some(p) = self.answers.get_mut(&get)
                && p.len() > 1
            {
                // Effects that have a mode tell it once they are on.
                let mode = value == 1 && LEVELS.iter().any(|l| l.1 == get && l.2 == 2);
                p.resize(p.len().max(if mode { 3 } else { at + 1 }), 1);
                p[at] = value;
            }
        }
        // One of LDAC and multipoint is always on.
        let other = match f.command {
            cmd::SET_LDAC => Some(cmd::GET_1TO2_STATUS),
            cmd::SET_1TO2 => Some(cmd::GET_LDAC_STATUS),
            _ => None,
        };
        if let Some(p) = other.and_then(|id| self.answers.get_mut(&id)) {
            *p = vec![0, 1 - value.min(1)];
        }
        (Vec::new(), other.is_some() || f.command == cmd::SET_LE_AUDIO)
    }

    fn take_qtil(&mut self, f: &Frame) -> Vec<Frame> {
        let Some((feature, qtil::TYPE_COMMAND, id)) = qtil::split(f) else { return Vec::new() };
        let known = feature == qtil::FEATURE_BASIC || self.gaia.chunks(2).any(|g| g[0] == feature);
        if self.gaia.is_empty() || !known {
            return Vec::new();
        }
        let band = f.payload.first().map_or(0, |&b| b as usize * 7);
        let payload = match (feature, id) {
            (qtil::FEATURE_BASIC, qtil::BASIC_GET_SUPPORTED_FEATURES) => [&[0], &self.gaia[..]].concat(),
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_PRESETS) => vec![8, 0, 1, 2, 3, 6, 8, 9, qtil::PRESET_USER],
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_SELECTED) => vec![self.eq_selected],
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_SELECT) => {
                self.eq_selected = f.payload[0];
                f.payload.clone()
            }
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_USER_BAND_COUNT) => vec![(self.eq_bands.len() / 7) as u8],
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_GET_USER_BANDS) => {
                let end = (f.payload[1] as usize + 1) * 7;
                [&f.payload[..2], &self.eq_bands[band..end]].concat()
            }
            (qtil::FEATURE_MUSIC_PROCESSING, qtil::EQ_SET_USER_GAINS) => {
                self.eq_bands[band + 5..band + 7].copy_from_slice(&f.payload[2..4]);
                Vec::new()
            }
            _ => Vec::new(),
        };
        let frame = |kind, payload| Frame { vendor: f.vendor, command: qtil::command(feature, kind, id), payload };
        let mut out = vec![frame(qtil::TYPE_RESPONSE, payload)];
        if (feature, id, &f.payload[..]) == (qtil::FEATURE_EARBUD_FIT, qtil::FIT_SET_TEST, &[1]) {
            out.push(frame(qtil::TYPE_NOTIFICATION, vec![1, 2]));
        }
        out
    }

    fn settings_packet(&self, only: Option<u8>) -> Vec<u8> {
        let items: Vec<u8> = self
            .items
            .iter()
            .filter(|(id, _)| only.map_or(![item::LDAC, item::MULTIPOINT].contains(id), |o| o == **id))
            .flat_map(|(&id, &value)| [id, 1, value])
            .collect();
        [&[0xFF, items.len() as u8], &items[..]].concat()
    }
}

type Shared = Arc<Mutex<Memory>>;

fn lock(memory: &Shared) -> MutexGuard<'_, Memory> {
    memory.lock().unwrap_or_else(|e| e.into_inner())
}

/// Delays of real earbuds are only in the way here.
const FAST: Timing = Timing {
    ready: Duration::ZERO,
    pace: Duration::ZERO,
    answer: Duration::from_millis(100),
    quiet: Duration::from_millis(40),
    settle: Duration::from_millis(5),
    settle_more: Duration::from_millis(5),
    running: Duration::from_millis(50),
    before_fit_test: Duration::from_millis(5),
};

/// Fit tests take a moment, so that the GUI has something to show.
const FIT_TIME: Duration = Duration::from_millis(300);

struct SimLink {
    kind: LinkKind,
    /// Qualcomm models use bare frames over Bluetooth LE.
    bare: bool,
    memory: Shared,
    decoder: Mutex<Decoder>,
    /// Gone once the earbuds restarted.
    tx: Mutex<Option<Sender<Vec<u8>>>>,
}

impl Link for SimLink {
    fn kind(&self) -> LinkKind {
        self.kind
    }

    fn timing(&self) -> Timing {
        FAST
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        let mut sender = self.tx.lock().unwrap();
        let Some(tx) = sender.clone() else { return err("the simulated earbuds are restarting") };
        if self.bare && data.first() == Some(&0xFF) {
            // "Unknown vendor FF04", as a Qualcomm model answers to a full frame.
            let _ = tx.send(vec![0xFF, 0x04, 0x01, 0x80, 0x01]);
            return Ok(());
        }
        let frames = if self.bare {
            Frame::decode_bare(data).into_iter().collect()
        } else {
            self.decoder.lock().unwrap().push(data)
        };
        for frame in frames {
            let (answers, restart) = lock(&self.memory).take(frame);
            if restart {
                *sender = None;
            }
            for (i, answer) in answers.into_iter().enumerate() {
                let bytes = if self.bare { answer.encode_bare() } else { answer.encode() };
                if i == 0 {
                    let _ = tx.send(bytes);
                } else {
                    let tx = tx.clone();
                    thread::spawn(move || {
                        thread::sleep(FIT_TIME);
                        let _ = tx.send(bytes);
                    });
                }
            }
        }
        Ok(())
    }
}

struct SimGatt {
    memory: Shared,
    tx: Sender<(u16, Vec<u8>)>,
}

impl Gatt for SimGatt {
    fn timing(&self) -> Timing {
        FAST
    }

    fn read(&self, id: u16) -> Result<Vec<u8>> {
        let memory = lock(&self.memory);
        match memory.values.get(&id) {
            _ if id == qcy::SETTINGS => Ok(memory.settings_packet(None)),
            Some(value) => Ok(value.clone()),
            None => err("no such characteristic"),
        }
    }

    fn write(&self, id: u16, data: &[u8]) -> Result<()> {
        let mut memory = lock(&self.memory);
        if id == qcy::GESTURES {
            for pair in memory.values.get_mut(&id).expect("gestures").as_chunks_mut::<2>().0 {
                if pair[0] == data[0] {
                    pair[1] = data[1];
                }
            }
        }
        if id == qcy::COMMAND {
            for (id, value) in qcy::items(data) {
                if id == item::REQUEST {
                    let _ = self.tx.send((qcy::SETTINGS, memory.settings_packet(Some(value[0]))));
                } else if let Some(v) = memory.items.get_mut(&id) {
                    *v = value[0];
                }
            }
        }
        Ok(())
    }
}

/// Simulated earbuds as if they were paired with this PC.
pub struct Simulator {
    earbuds: Vec<Simulated>,
    /// Print every chunk sent and received.
    pub trace: bool,
}

#[derive(Clone)]
struct Simulated {
    earbuds: Earbuds,
    qualcomm: bool,
    memory: Shared,
}

impl Simulator {
    /// The first one counts as connected.
    pub fn new(models: &[&SimModel]) -> Self {
        let earbuds = models
            .iter()
            .enumerate()
            .map(|(i, m)| {
                // Made-up addresses; 02 is the mark of those.
                let earbuds = Earbuds { address: 0x0200_0000_0000 + i as u64, name: m.name.into(), connected: i == 0 };
                Simulated { earbuds, qualcomm: !m.gaia.is_empty(), memory: Arc::new(Mutex::new(Memory::new(m))) }
            })
            .collect();
        Simulator { earbuds, trace: false }
    }

    /// The commands the earbuds number `index` got so far, as `(command, payload)`.
    pub fn received(&self, index: usize) -> Vec<(u16, Vec<u8>)> {
        lock(&self.earbuds[index].memory).received.iter().map(|f| (f.command, f.payload.clone())).collect()
    }

    /// Changes one answer of earbuds number `index`.
    pub fn set_answer(&self, index: usize, id: u16, payload: &[u8]) {
        lock(&self.earbuds[index].memory).answers.insert(id, payload.to_vec());
    }

    /// A second view of the same earbuds (the controller takes one for itself).
    pub fn share(&self) -> Simulator {
        Simulator { earbuds: self.earbuds.clone(), trace: self.trace }
    }

    fn at(&self, earbuds: &Earbuds) -> Result<&Simulated> {
        self.earbuds.iter().find(|s| s.earbuds.address == earbuds.address).map_or_else(|| err("no such earbuds"), Ok)
    }
}

impl Connector for Simulator {
    fn earbuds(&self) -> Result<Vec<Earbuds>> {
        Ok(self.earbuds.iter().map(|s| s.earbuds.clone()).collect())
    }

    fn open_device(&self, earbuds: &Earbuds, link: LinkChoice) -> Result<Device> {
        let simulated = self.at(earbuds)?;
        let model = Model::from_name(&earbuds.name);
        let kind = link.order(model.is_qualcomm())[0];
        let (tx, rx) = mpsc::channel();
        let link = SimLink {
            kind,
            bare: kind == LinkKind::Ble && simulated.qualcomm,
            memory: simulated.memory.clone(),
            decoder: Mutex::default(),
            tx: Mutex::new(Some(tx)),
        };
        Device::new(Box::new(link), rx, model.chip.map(|_| model.is_qualcomm()), self.trace())
    }

    fn open_qcy(&self, earbuds: &Earbuds) -> Result<OpenGatt> {
        let (tx, rx) = mpsc::channel();
        Ok((Box::new(SimGatt { memory: self.at(earbuds)?.memory.clone(), tx }), rx))
    }

    fn trace(&self) -> Option<Trace> {
        self.trace.then(trace_to_stderr)
    }

    fn restart_waits(&self) -> (Duration, Duration) {
        (Duration::from_millis(50), Duration::from_millis(50))
    }
}
