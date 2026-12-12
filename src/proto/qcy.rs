//! QCY's protocol, spoken by the models QCY builds for SOUNDPEATS (Capsule3 Pro, Pro+).
//!
//! One GATT service. Settings travel as items `<id> <len> <value...>` in a packet
//! `FF <len> <items...>`; version, battery and touch gestures have characteristics of their
//! own. The earbuds use another Bluetooth address for LE than for audio and tell the audio
//! one in their advertisements.

use crate::feature::{ACTION_GAME_MODE, ACTION_NOISE_CONTROL, ACTION_NONE, NoiseControl};

/// The service and its characteristics, as the 16-bit part of Bluetooth's base UUID.
pub const SERVICE: u16 = 0xA001;
/// Text, e.g. `SPTS04_20221202_V62`.
pub const VERSION: u16 = 0x0007;
/// Left, right and case; see [`battery`].
pub const BATTERY: u16 = 0x0008;
/// `(gesture, action)` pairs; see [`key_mapping`].
pub const GESTURES: u16 = 0x000D;
/// Packets to the earbuds.
pub const COMMAND: u16 = 0x1001;
/// Packets from the earbuds: the current settings.
pub const SETTINGS: u16 = 0x1002;
/// Prompt language and EQ: only read, to get to know a model.
pub const PROMPT_LANGUAGE: u16 = 0x0009;
pub const EQ: u16 = 0x000B;

/// Company id in the advertisements.
pub const COMPANY: u16 = 0x522C;

/// Items.
pub mod item {
    pub const GAME_MODE: u8 = 0x09;
    pub const NOISE_CONTROL: u8 = 0x0C;
    /// Touch controls off.
    pub const TOUCH_OFF: u8 = 0x10;
    pub const LDAC: u8 = 0x23;
    pub const MULTIPOINT: u8 = 0x24;
    /// Asks for another item; the answer comes as a notification of `SETTINGS`.
    pub const REQUEST: u8 = 0xFE;
}

const START: u8 = 0xFF;

/// A packet with one item.
pub fn packet(id: u8, value: &[u8]) -> Vec<u8> {
    let mut p = vec![START, value.len() as u8 + 2, id, value.len() as u8];
    p.extend_from_slice(value);
    p
}

/// The items of a packet. Stops at the first thing that makes no sense.
pub fn items(packet: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let Some((&[START, len], mut rest)) = packet.split_first_chunk::<2>() else { return out };
    rest = &rest[..rest.len().min(len as usize)];
    while let Some((&[id, n], after)) = rest.split_first_chunk::<2>() {
        let Some((value, next)) = after.split_at_checked(n as usize) else { break };
        out.push((id, value));
        rest = next;
    }
    out
}

const NOISE_CONTROL: &[(u8, NoiseControl)] =
    &[(0x02, NoiseControl::Off), (0x63, NoiseControl::Anc), (0xA5, NoiseControl::Transparency)];

pub fn noise_control(code: u8) -> Option<NoiseControl> {
    NOISE_CONTROL.iter().find(|m| m.0 == code).map(|m| m.1)
}

pub fn noise_control_code(mode: NoiseControl) -> Option<u8> {
    NOISE_CONTROL.iter().find(|m| m.1 == mode).map(|m| m.0)
}

/// Game mode and the touch setting are 1 for on and 2 for off; LDAC and multipoint 1 and 0.
pub fn switch_code(id: u8, on: bool) -> u8 {
    match (on, id) {
        (true, _) => 1,
        (false, item::GAME_MODE | item::TOUCH_OFF) => 2,
        (false, _) => 0,
    }
}

/// Percent of left, right and case. Bit 7 means charging.
pub fn battery(value: &[u8]) -> [Option<u8>; 3] {
    std::array::from_fn(|i| value.get(i).map(|b| b & 0x7F).filter(|&p| p <= 100))
}

/// QCY's numbers for our gestures and actions (see `feature`).
const GESTURE_CODES: &[(u8, u8)] = &[(1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (6, 6), (9, 7), (10, 8)];
const ACTION_CODES: &[(u8, u8)] =
    &[(0, ACTION_NONE), (1, 3), (2, 5), (3, 6), (4, 8), (5, 1), (6, 2), (7, ACTION_GAME_MODE), (11, ACTION_NOISE_CONTROL)];

/// `(gesture, action)` pairs in our own numbers; gestures we have no name for are left out.
pub fn key_mapping(value: &[u8]) -> Vec<(u8, u8)> {
    let ours = |codes: &[(u8, u8)], code: u8| codes.iter().find(|c| c.0 == code).map(|c| c.1);
    let pairs = value.as_chunks::<2>().0;
    pairs.iter().filter_map(|&[g, a]| Some((ours(GESTURE_CODES, g)?, ours(ACTION_CODES, a).unwrap_or(ACTION_NONE)))).collect()
}

/// What to write to [`GESTURES`] for one of our `(gesture, action)` pairs.
pub fn key_mapping_payload(gesture: u8, action: u8) -> Option<Vec<u8>> {
    let theirs = |codes: &[(u8, u8)], ours: u8| codes.iter().find(|c| c.1 == ours).map(|c| c.0);
    Some(vec![theirs(GESTURE_CODES, gesture)?, theirs(ACTION_CODES, action)?])
}

/// The addresses in the manufacturer data of an advertisement: the two earbuds' audio
/// addresses, in their own peculiar byte order.
pub fn advertised_addresses(data: &[u8]) -> Vec<u64> {
    [[12, 11, 13, 16, 15, 14], [19, 18, 20, 23, 22, 21]]
        .iter()
        .filter_map(|order| order.iter().try_fold(0u64, |a, &i| Some(a << 8 | u64::from(*data.get(i)?))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets() {
        assert_eq!(packet(item::NOISE_CONTROL, &[0x63]), [0xFF, 3, 0x0C, 1, 0x63]);
        assert_eq!(packet(item::REQUEST, &[item::MULTIPOINT]), [0xFF, 3, 0xFE, 1, 0x24]);
        let all = [0xFF, 9, 0x0C, 1, 0xA5, 0x09, 1, 2, 0x13, 1, 7];
        assert_eq!(items(&all), [(0x0C, &[0xA5][..]), (0x09, &[2][..]), (0x13, &[7][..])]);
        assert_eq!(items(&[0xFF, 4, 0x0C, 1, 0x02, 0x10]), [(0x0C, &[2][..])], "cut short");
        assert_eq!(items(&[0x00, 3, 0x0C, 1, 0x02]), []);
        assert_eq!(items(&[]), []);
    }

    #[test]
    fn values() {
        for mode in NoiseControl::COMMON {
            assert_eq!(noise_control(noise_control_code(mode).unwrap()), Some(mode));
        }
        assert_eq!(noise_control_code(NoiseControl::Weak), None);
        assert_eq!((switch_code(item::GAME_MODE, false), switch_code(item::LDAC, false)), (2, 0));
        // Read from a real Capsule3 Pro; the case was not there.
        assert_eq!(battery(&[0x63, 0x64, 0x00]), [Some(99), Some(100), Some(0)]);
        assert_eq!(battery(&[0x80 | 50, 0x7F]), [Some(50), None, None]);
    }

    #[test]
    fn gestures() {
        // Read from a real Capsule3 Pro.
        let value = [1, 6, 2, 5, 3, 1, 4, 1, 5, 7, 6, 4, 7, 0, 8, 0, 0, 0, 0, 0];
        assert_eq!(key_mapping(&value), [(1, 2), (2, 1), (3, 3), (4, 3), (5, 4), (6, 8)]);
        assert_eq!(key_mapping(&[9, 11, 10, 3]), [(7, 7), (8, 6)]);
        for (g, a) in [(1, 1), (7, 7), (8, 6), (5, 0)] {
            assert_eq!(key_mapping(&key_mapping_payload(g, a).unwrap()), [(g, a)]);
        }
        assert_eq!(key_mapping_payload(9, 1), None);
    }

    #[test]
    fn addresses() {
        let mut data = [0u8; 24];
        for (i, at) in [12, 11, 13, 16, 15, 14].into_iter().enumerate() {
            data[at] = 0xA0 + i as u8;
        }
        assert_eq!(advertised_addresses(&data), [0xA0A1_A2A3_A4A5, 0]);
        assert_eq!(advertised_addresses(&data[..20]), [0xA0A1_A2A3_A4A5]);
        assert!(advertised_addresses(&[]).is_empty());
    }
}
