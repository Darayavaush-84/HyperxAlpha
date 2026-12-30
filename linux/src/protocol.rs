//! Wire format for the first generation Cloud Alpha Wireless.
//! Only the receiver can be addressed. The cabled headset uses a different report.
use serde::{Deserialize, Serialize};

pub(crate) const LEN: usize = 31;
const PREFIX: [u8; 2] = [0x21, 0xbb];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Query {
    Firmware = 0x02,
    Link = 0x03,
    Sidetone = 0x05,
    Level = 0x06,
    Timer = 0x07,
    Boom = 0x08,
    Voice = 0x09,
    Mute = 0x0a,
    Battery = 0x0b,
    Charging = 0x0c,
}

pub(crate) const RADIO: [Query; 8] = [
    Query::Battery,
    Query::Charging,
    Query::Boom,
    Query::Mute,
    Query::Sidetone,
    Query::Level,
    Query::Timer,
    Query::Voice,
];

impl Query {
    pub(crate) fn request(self) -> [u8; LEN] {
        let mut bytes = [0; LEN];
        bytes[..2].copy_from_slice(&PREFIX);
        bytes[2] = self as u8;
        bytes
    }
}

/// No arbitrary bytes, pairing, firmware, or gain tables are exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(
    tag = "control",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Change {
    Timer(u8),
    Voice(bool),
    Sidetone(bool),
    Level(i16),
    MicMute(bool),
}

fn valid_timer(v: u8) -> bool {
    matches!(v, 0 | 10 | 20 | 30)
}

impl Change {
    pub(crate) fn query(self) -> Query {
        match self {
            Self::MicMute(_) => Query::Mute,
            Self::Sidetone(_) => Query::Sidetone,
            Self::Level(_) => Query::Level,
            Self::Timer(_) => Query::Timer,
            Self::Voice(_) => Query::Voice,
        }
    }

    pub(crate) fn request(self) -> Option<[u8; LEN]> {
        let mut bytes = [0; LEN];
        bytes[..2].copy_from_slice(&PREFIX);
        match self {
            Self::MicMute(on) => bytes[2..4].copy_from_slice(&[0x15, on.into()]),
            Self::Sidetone(on) => bytes[2..4].copy_from_slice(&[0x10, on.into()]),
            Self::Level(n @ -4..=18) => {
                bytes[2] = 0x11;
                bytes[3..5].copy_from_slice(&n.to_be_bytes());
            }
            Self::Timer(n) if valid_timer(n) => bytes[2..4].copy_from_slice(&[0x12, n]),
            Self::Voice(on) => bytes[2..4].copy_from_slice(&[0x13, on.into()]),
            _ => return None,
        }
        Some(bytes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Value {
    Firmware([u8; 4]),
    Link(bool),
    Setting(Change),
    Boom(bool),
    Mute(bool),
    Battery(u8),
    Charging(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    // Events update state but cannot acknowledge an outstanding request.
    pub(crate) reply: Option<Query>,
    pub(crate) value: Value,
}

fn flag(b: u8) -> Option<bool> {
    match b {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn parse(frame: &[u8]) -> Option<Reading> {
    if frame.len() != LEN || frame[..2] != PREFIX {
        return None;
    }
    let code = frame[2];
    let b = frame[3];
    let (query, value) = match code {
        0x02 => {
            let v: [u8; 4] = frame[3..7].try_into().ok()?;
            if v == [0; 4] || v == [255; 4] {
                return None;
            }
            (Query::Firmware, Value::Firmware(v))
        }
        0x03 | 0x24 if matches!(b, 1 | 2) => (Query::Link, Value::Link(b == 2)),
        0x05 | 0x22 => (Query::Sidetone, Value::Setting(Change::Sidetone(flag(b)?))),
        0x06 => {
            let level = i16::from_be_bytes([b, frame[4]]);
            if !(-4..=18).contains(&level) {
                return None;
            }
            (Query::Level, Value::Setting(Change::Level(level)))
        }
        0x07 if valid_timer(b) => (Query::Timer, Value::Setting(Change::Timer(b))),
        0x08 | 0x20 => (Query::Boom, Value::Boom(flag(b)?)),
        0x09 => (Query::Voice, Value::Setting(Change::Voice(flag(b)?))),
        0x0a | 0x23 => (Query::Mute, Value::Mute(flag(b)?)),
        0x21 if b <= 10 => (Query::Battery, Value::Battery(b)),
        0x0b | 0x25 if b <= 100 => (Query::Battery, Value::Battery(b)),
        0x0c | 0x26 => (Query::Charging, Value::Charging(flag(b)?)),
        _ => return None,
    };
    Some(Reading {
        reply: (code == query as u8).then_some(query),
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_status_requests_are_produced_by_queries() {
        let keys = [Query::Firmware, Query::Link].into_iter().chain(RADIO);
        let mut codes = Vec::new();
        for key in keys {
            let frame = key.request();
            assert_eq!(frame[..2], PREFIX);
            assert_eq!(frame.len(), 31);
            assert!(frame[3..].iter().all(|b| *b == 0));
            codes.push(frame[2]);
        }
        codes.sort();
        assert_eq!(codes, [2, 3, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn rejects_other_reports_truncation_and_invalid_fields() {
        let mut b = Query::Battery.request();
        for n in 0..LEN {
            assert!(parse(&b[..n]).is_none());
        }
        assert!(parse(&[0; 37]).is_none());
        for (code, value) in [
            (0, 0),
            (3, 0),
            (3, 3),
            (10, 2),
            (5, 2),
            (7, 1),
            (7, 255),
            (9, 2),
            (11, 101),
            (12, 2),
            (0x21, 11),
            (0x25, 255),
            (0x12, 30),
            (0x41, 0),
        ] {
            b[2..4].copy_from_slice(&[code, value]);
            assert_eq!(parse(&b), None);
        }
        for i in [0, 1] {
            b = Query::Battery.request();
            b[i] ^= 0x01;
            assert_eq!(parse(&b), None);
        }
    }

    #[test]
    fn levels_are_signed_big_endian_and_bounded() {
        for n in [-257_i16, -5, -4, -1, 0, 1, 18, 19, 255, 256] {
            let mut b = Query::Level.request();
            b[3..5].copy_from_slice(&n.to_be_bytes());
            let setting = Change::Level(n);
            if (-4..=18).contains(&n) {
                assert_eq!(parse(&b).unwrap().value, Value::Setting(setting));
                b[2] = 0x11;
                assert_eq!(setting.request(), Some(b));
            } else {
                assert_eq!(setting.request(), None);
                assert_eq!(parse(&b), None);
            }
        }
        assert_eq!(
            &Change::Level(-4).request().unwrap()[..5],
            &[0x21, 0xbb, 0x11, 0xff, 0xfc]
        );
    }

    #[test]
    fn events_are_never_answers() {
        for (event, key) in [
            (0x20, 8),
            (0x21, 11),
            (0x22, 5),
            (0x23, 10),
            (0x24, 3),
            (0x25, 11),
            (0x26, 12),
        ] {
            let mut msg = Query::Link.request();
            msg[3] = 1;
            msg[2] = event;
            let asynchronous = parse(&msg).unwrap();
            assert_eq!(asynchronous.reply, None);
            msg[2] = key;
            let response = parse(&msg).unwrap();
            assert_eq!(response.reply.unwrap() as u8, key);
            assert_eq!(response.value, asynchronous.value);
        }
    }

    #[test]
    fn only_known_controls_and_durations() {
        for n in 0..=u8::MAX {
            assert_eq!(
                Change::Timer(n).request().is_some(),
                [0, 10, 20, 30].contains(&n)
            );
        }
        for (setting, code, b) in [
            (Change::MicMute(true), 0x15, 1),
            (Change::MicMute(false), 0x15, 0),
            (Change::Voice(true), 0x13, 1),
            (Change::Sidetone(false), 0x10, 0),
            (Change::Timer(0), 0x12, 0),
            (Change::Timer(20), 0x12, 20),
        ] {
            let bytes = setting.request().unwrap();
            assert_eq!(bytes[..4], [0x21, 0xbb, code, b]);
            assert_eq!(bytes[4..], [0; 27]);
        }
        for s in [
            r#"{"control":"mute","value":false}"#,
            r#"{"control":"raw","value":65}"#,
            r#"{"control":"voice","value":1}"#,
            r#"{"control":"timer","value":-1}"#,
        ] {
            assert!(serde_json::from_str::<Change>(s).is_err());
        }
    }
}

#[cfg(test)]
mod captured {
    use super::*;
    use crate::{Snapshot, Status};

    #[test]
    fn replay_five_original_sessions_and_two_charging_checks() {
        let mut state = Snapshot::default();
        let mut pending = None;
        let mut answers = 0;
        let mut events = Vec::new();
        let mut sessions = Vec::new();
        let mut name = "";
        for line in include_str!("../tests/data/radio.txt").lines().chain([""]) {
            if line.starts_with('[') {
                name = line;
                state = Snapshot::default();
                if name == "[eventi-01]" {
                    state.apply(Value::Link(true));
                }
            } else if let Some(code) = line.strip_prefix("> ") {
                assert!(pending.is_none());
                pending = Some(u8::from_str_radix(code, 16).unwrap());
            } else if let Some(hex) = line.strip_prefix("< ") {
                let mut bytes = hex
                    .split_whitespace()
                    .map(|s| u8::from_str_radix(s, 16).unwrap())
                    .collect::<Vec<_>>();
                bytes.resize(LEN, 0);
                let r = parse(&bytes).unwrap();
                if let Some(q) = r.reply {
                    assert_eq!(pending.take(), Some(q as u8));
                    answers += 1;
                } else {
                    events.push(r.value);
                }
                state.apply(r.value);
            } else if !name.is_empty() {
                assert!(pending.is_none());
                sessions.push(state.clone());
                name = "";
            }
        }
        assert_eq!(answers, 39);
        assert_eq!(sessions.len(), 7);
        assert_eq!(&events[..2], &[Value::Mute(true), Value::Mute(false)]);
        assert_eq!(events.len(), 5);
        assert_eq!(sessions[1].status, Status::Disconnected);
        let full = &sessions[4];
        assert_eq!(full.receiver_firmware.as_deref(), Some("4.1.0.7"));
        assert_eq!(full.headset.level, Some(-4));
        assert_eq!(full.headset.timer, Some(30));
        assert_eq!(full.headset.voice, Some(true));
        assert_eq!(full.headset.charging, Some(false));
        assert_eq!(full.headset.battery, Some(75));
        assert_eq!(sessions[5].headset.charging, Some(true));
        assert_eq!(sessions[6].headset.battery, Some(39));
    }
}
