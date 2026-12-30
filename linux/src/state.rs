use crate::protocol::{Change, Query, Value};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Searching,
    NoDongle,
    Disconnected,
    Connected,
    Denied,
    Busy,
    Multiple,
    Unsupported,
    Timeout,
    IoError,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Searching => "Ricerca in corso",
            Self::NoDongle => "Ricevitore USB assente",
            Self::Disconnected => "Ricevitore presente, cuffie scollegate",
            Self::Connected => "Cuffie collegate",
            Self::Denied => "Accesso al ricevitore negato",
            Self::Busy => "Ricevitore occupato",
            Self::Multiple => "Più ricevitori rilevati",
            Self::Unsupported => "Interfaccia USB non riconosciuta",
            Self::Timeout => "Il ricevitore non risponde",
            Self::IoError => "Comunicazione USB interrotta",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cable {
    pub product: String,
    /// USB bcdDevice, not a radio firmware query or an association identifier.
    pub revision: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Headset {
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub boom: Option<bool>,
    pub muted: Option<bool>,
    pub sidetone: Option<bool>,
    pub level: Option<i16>,
    pub timer: Option<u8>,
    pub voice: Option<bool>,
}

impl Headset {
    pub(crate) fn get(&self, query: Query) -> Option<Change> {
        match query {
            Query::Mute => self.muted.map(Change::MicMute),
            Query::Timer => self.timer.map(Change::Timer),
            Query::Voice => self.voice.map(Change::Voice),
            Query::Sidetone => self.sidetone.map(Change::Sidetone),
            Query::Level => self.level.map(Change::Level),
            _ => None,
        }
    }

    pub(crate) fn set(&mut self, value: Change) {
        match value {
            Change::MicMute(v) => self.muted = Some(v),
            Change::Sidetone(v) => self.sidetone = Some(v),
            Change::Timer(v) => self.timer = Some(v),
            Change::Voice(v) => self.voice = Some(v),
            Change::Level(v) => self.level = Some(v),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub status: Status,
    pub receiver_firmware: Option<String>,
    pub cable: Option<Cable>,
    pub headset: Headset,
    /// A delayed action from a previous radio connection must never be replayed.
    pub generation: u64,
    pub last_sync: Option<u64>,
}

impl Snapshot {
    pub(crate) fn transition(&mut self, status: Status) {
        if self.status == status {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.status = status;
        self.headset = Headset::default();
        self.last_sync = None;
        if !matches!(status, Status::Connected | Status::Disconnected) {
            self.receiver_firmware = None;
        }
    }

    pub(crate) fn invalidate(&mut self, q: Query) {
        let h = &mut self.headset;
        match q {
            Query::Firmware => self.receiver_firmware = None,
            Query::Link => self.transition(Status::Timeout),
            Query::Battery => h.battery = None,
            Query::Charging => h.charging = None,
            Query::Boom => h.boom = None,
            Query::Mute => h.muted = None,
            Query::Sidetone => h.sidetone = None,
            Query::Level => h.level = None,
            Query::Timer => h.timer = None,
            Query::Voice => h.voice = None,
        }
    }

    pub(crate) fn apply(&mut self, value: Value) {
        match value {
            Value::Link(true) => self.transition(Status::Connected),
            Value::Link(false) => self.transition(Status::Disconnected),
            Value::Firmware([a, b, c, d]) => {
                self.receiver_firmware = Some(format!("{a}.{b}.{c}.{d}"))
            }
            _ if self.status != Status::Connected => (),
            Value::Battery(v) => self.headset.battery = Some(v),
            Value::Charging(v) => self.headset.charging = Some(v),
            Value::Boom(v) => self.headset.boom = Some(v),
            Value::Mute(v) => self.headset.muted = Some(v),
            Value::Setting(setting) => self.headset.set(setting),
        }
    }

    pub(crate) fn validate(&self, change: Change, generation: u64) -> Result<bool, &'static str> {
        if self.status != Status::Connected || self.generation != generation {
            return Err("Collegamento cambiato. Controlla lo stato delle cuffie.");
        }
        if change.request().is_none() {
            return Err("Valore non supportato.");
        }
        let current = self
            .headset
            .get(change.query())
            .ok_or("Impostazione ancora da leggere.")?;
        if matches!(change, Change::MicMute(_)) && self.headset.boom != Some(true) {
            return Err("Verifica che il microfono sia inserito.");
        }
        if matches!(change, Change::Level(_))
            && (self.headset.sidetone != Some(true)
                || self.headset.boom != Some(true)
                || self.headset.muted != Some(false))
        {
            return Err("Per regolare il ritorno servono microfono e ritorno voce attivi.");
        }
        Ok(current != change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_combinations_are_independent() {
        let mut s = Snapshot::default();
        s.apply(Value::Link(true));
        for mute in [true, false] {
            for sidetone in [true, false] {
                s.apply(Value::Setting(Change::Sidetone(sidetone)));
                s.apply(Value::Mute(mute));
                assert_eq!(s.headset.muted, Some(mute));
                assert_eq!(s.headset.sidetone, Some(sidetone));
                s.apply(Value::Boom(false));
                assert_eq!(s.headset.muted, Some(mute));
                assert_eq!(s.headset.sidetone, Some(sidetone));
            }
        }
    }

    #[test]
    fn radio_changes_drop_old_telemetry() {
        let mut s = Snapshot::default();
        s.apply(Value::Link(true));
        let generation = s.generation;
        s.apply(Value::Firmware([4, 1, 0, 7]));
        s.apply(Value::Battery(82));
        s.apply(Value::Link(true));
        assert_eq!(s.headset.battery, Some(82));
        s.apply(Value::Link(false));
        s.apply(Value::Battery(12));
        assert_eq!(s.headset, Headset::default());
        assert_eq!(s.receiver_firmware.as_deref(), Some("4.1.0.7"));
        s.apply(Value::Link(true));
        s.apply(Value::Setting(Change::Voice(true)));
        assert!(s.validate(Change::Voice(false), generation).is_err());
        s.transition(Status::NoDongle);
        assert!(s.receiver_firmware.is_none());
    }
}
