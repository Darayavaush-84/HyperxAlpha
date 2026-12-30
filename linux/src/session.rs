//! Exactly one owner and one outstanding request. No background preference replay.
use crate::{
    protocol::{Change, LEN, Query, RADIO, Value, parse},
    state::{Snapshot, Status},
};
use std::io;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_millis(1100);

pub(crate) trait Transport {
    fn send(&mut self, frame: [u8; LEN]) -> io::Result<()>;
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;
}

pub(crate) struct Session<'a, T: Transport> {
    pub device: &'a mut T,
    pub state: &'a mut Snapshot,
}

impl<T: Transport> Session<'_, T> {
    /// Unsolicited replies, including a late answer to a timed-out query, are discarded.
    pub fn events(&mut self) -> io::Result<()> {
        for _ in 0..64 {
            let Some(frame) = self.device.receive(Duration::ZERO)? else {
                return Ok(());
            };
            if let Some(reading) = parse(&frame)
                && reading.reply.is_none()
            {
                self.state.apply(reading.value);
            }
        }
        Ok(())
    }

    fn query(&mut self, query: Query) -> io::Result<bool> {
        self.events()?;
        if !matches!(query, Query::Link | Query::Firmware) && self.state.status != Status::Connected
        {
            return Ok(false);
        }
        self.device.send(query.request())?;
        let until = Instant::now() + TIMEOUT;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let Some(bytes) = self.device.receive(left)? else {
                break;
            };
            let Some(reading) = parse(&bytes) else {
                continue;
            };
            if reading.reply == Some(query) {
                self.state.apply(reading.value);
                return Ok(true);
            }
            if reading.reply.is_none() {
                self.state.apply(reading.value);
                if reading.value == Value::Link(false) && query != Query::Firmware {
                    return Ok(false);
                }
            }
        }
        self.state.invalidate(query);
        Ok(false)
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        if !self.query(Query::Link)? {
            return Ok(());
        }
        if self.state.receiver_firmware.is_none() {
            self.query(Query::Firmware)?;
        }
        let mut missed = 0;
        for key in RADIO {
            if self.state.status != Status::Connected {
                break;
            }
            if self.query(key)? {
                missed = 0;
            } else if self.state.status == Status::Connected {
                missed += 1;
                if missed >= 2 {
                    self.state.transition(Status::Timeout);
                    return Ok(());
                }
            }
        }
        self.state.last_sync = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|t| t.as_secs());
        Ok(())
    }

    /// A volume command can also propagate the USB mute bit to the radio.
    pub fn check_mixer(&mut self, mic: bool, generation: u64) -> io::Result<bool> {
        if self.state.generation != generation || !self.query(Query::Link)? {
            return Ok(false);
        }
        if mic && (!self.query(Query::Boom)? || !self.query(Query::Mute)?) {
            return Ok(false);
        }
        self.events()?;
        Ok(self.state.status == Status::Connected && self.state.generation == generation)
    }

    /// The caller can only request a typed user action. Verify before and after;
    /// never resend a write when the device response is ambiguous.
    pub fn change(
        &mut self,
        change: Change,
        generation: u64,
    ) -> io::Result<Result<(), &'static str>> {
        self.events()?;
        if let Err(e) = self.state.validate(change, generation) {
            return Ok(Err(e));
        }
        let key = change.query();
        let before = self.state.headset.get(key);
        if !self.query(Query::Link)? || self.state.generation != generation || !self.query(key)? {
            return Ok(Err(
                "Collegamento non confermato. Nessuna modifica inviata.",
            ));
        }
        if key == Query::Mute && !self.query(Query::Boom)? {
            return Ok(Err("Asta del microfono non rilevata."));
        }
        self.events()?;
        match self.state.validate(change, generation) {
            Err(e) => return Ok(Err(e)),
            Ok(false) => return Ok(Ok(())),
            Ok(true) if before != self.state.headset.get(key) => {
                return Ok(Err("Il valore è cambiato sulle cuffie. Ricontrollalo."));
            }
            Ok(true) => {}
        }
        let Some(packet) = change.request() else {
            return Ok(Err("Impostazione non valida."));
        };
        self.device.send(packet)?;
        if key == Query::Mute {
            // The receiver may still cache the old state until the radio confirms.
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(55));
                if !self.query(key)? || self.state.generation != generation {
                    break;
                }
                if self.state.headset.get(key) == Some(change) {
                    return Ok(Ok(()));
                }
            }
            return Ok(Err("Mute non confermato. Controlla il LED del microfono."));
        }
        if !self.query(key)?
            || self.state.generation != generation
            || self.state.headset.get(key) != Some(change)
        {
            return Ok(Err(
                "Modifica non confermata dalle cuffie. Controlla il valore letto.",
            ));
        }
        Ok(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Fake {
        sent: Vec<[u8; LEN]>,
        queue: VecDeque<Vec<u8>>,
        script: VecDeque<Vec<Vec<u8>>>,
    }
    impl Transport for Fake {
        fn send(&mut self, bytes: [u8; LEN]) -> io::Result<()> {
            self.sent.push(bytes);
            self.queue
                .extend(self.script.pop_front().unwrap_or_default());
            Ok(())
        }
        fn receive(&mut self, _: Duration) -> io::Result<Option<Vec<u8>>> {
            Ok(self.queue.pop_front())
        }
    }

    fn report(code: u8, value: u8) -> Vec<u8> {
        let mut b = vec![0; LEN];
        b[..4].copy_from_slice(&[0x21, 0xbb, code, value]);
        b
    }

    fn connected() -> Snapshot {
        let mut state = Snapshot::default();
        state.apply(Value::Link(true));
        state.apply(Value::Setting(Change::Timer(30)));
        state
    }

    #[test]
    fn refresh_is_read_only_even_when_mute_and_sidetone_differ() {
        let mut fake = Fake::default();
        let mut state = Snapshot::default();
        for (c, v) in [
            (3, 2),
            (2, 4),
            (11, 75),
            (12, 1),
            (8, 1),
            (10, 1),
            (5, 0),
            (6, 0),
            (7, 0),
            (9, 1),
        ] {
            fake.script.push_back(vec![report(c, v)]);
        }
        Session {
            device: &mut fake,
            state: &mut state,
        }
        .refresh()
        .unwrap();
        assert_eq!(fake.sent.len(), 10);
        assert!(
            fake.sent
                .iter()
                .all(|p| p[2] <= 12 && p[3..].iter().all(|b| *b == 0))
        );
        assert_eq!(state.headset.muted, Some(true));
        assert_eq!(state.headset.sidetone, Some(false));
        assert_eq!(state.headset.timer, Some(0));
    }

    #[test]
    fn an_event_and_late_reply_cannot_complete_a_different_query() {
        let mut fake = Fake::default();
        let mut state = connected();
        fake.script.push_back(vec![
            report(0x25, 80),
            report(0x23, 1),
            report(5, 1),
            report(12, 1),
        ]);
        let mut session = Session {
            device: &mut fake,
            state: &mut state,
        };
        assert!(session.query(Query::Charging).unwrap());
        assert_eq!(state.headset.battery, Some(80));
        assert_eq!(state.headset.muted, Some(true));
        assert_eq!(state.headset.sidetone, None);
        assert_eq!(state.headset.charging, Some(true));
    }

    #[test]
    fn loss_of_radio_stops_the_refresh() {
        let mut fake = Fake::default();
        let mut state = connected();
        fake.script.extend([
            vec![report(3, 2)],
            vec![report(2, 4)],
            vec![report(0x24, 1), report(11, 75)],
        ]);
        let mut s = Session {
            device: &mut fake,
            state: &mut state,
        };
        s.refresh().unwrap();
        s.events().unwrap();
        assert_eq!(state.status, Status::Disconnected);
        assert!(state.headset.battery.is_none());
        assert_eq!(fake.sent.len(), 3);
    }

    #[test]
    fn disconnected_queries_only_the_receiver() {
        let mut fake = Fake::default();
        let mut state = Snapshot::default();
        fake.script.extend([vec![report(3, 1)], vec![report(2, 4)]]);
        Session {
            device: &mut fake,
            state: &mut state,
        }
        .refresh()
        .unwrap();
        assert_eq!(state.status, Status::Disconnected);
        assert_eq!(
            fake.sent,
            [Query::Link.request(), Query::Firmware.request()]
        );
    }

    #[test]
    fn timeout_clears_the_field_and_drops_late_reply() {
        let mut fake = Fake::default();
        let mut state = connected();
        let mut s = Session {
            device: &mut fake,
            state: &mut state,
        };
        assert!(!s.query(Query::Timer).unwrap());
        s.device.queue.push_back(report(7, 10));
        s.events().unwrap();
        assert!(s.state.headset.timer.is_none());
        s.refresh().unwrap();
        assert_eq!(s.state.status, Status::Timeout);
    }

    #[test]
    fn user_write_requires_readback_and_is_not_retried() {
        for (answer, ok) in [
            (vec![report(7, 0)], true),
            (vec![report(0x12, 0)], false),
            (vec![report(7, 30)], false),
            (vec![], false),
        ] {
            let mut fake = Fake::default();
            let mut state = connected();
            fake.script.extend([
                vec![report(3, 2)],
                vec![report(7, 30)],
                vec![report(0x12, 0)],
                answer,
            ]);
            let generation = state.generation;
            let mut s = Session {
                device: &mut fake,
                state: &mut state,
            };
            assert_eq!(s.change(Change::Timer(0), generation).unwrap().is_ok(), ok);
            assert_eq!(
                fake.sent.iter().map(|p| p[2]).collect::<Vec<_>>(),
                [3, 7, 0x12, 7]
            );
        }
    }

    #[test]
    fn refuse_unknown_stale_or_already_current_settings() {
        let mut fake = Fake::default();
        let mut state = connected();
        let g = state.generation;
        let mut s = Session {
            device: &mut fake,
            state: &mut state,
        };
        for (v, id) in [
            (Change::Timer(20), g + 1),
            (Change::Timer(99), g),
            (Change::Voice(true), g),
        ] {
            assert!(s.change(v, id).unwrap().is_err());
        }
        assert!(s.device.sent.is_empty());
        s.device
            .script
            .extend([vec![report(3, 2)], vec![report(7, 30)]]);
        assert!(s.change(Change::Timer(30), g).unwrap().is_ok());
        assert_eq!(s.device.sent.len(), 2);
    }

    #[test]
    fn hardware_mute_is_absolute_and_confirmed_not_repeated() {
        for ack in [true, false] {
            let mut fake = Fake::default();
            let mut state = crate::demo();
            for (c, v) in [
                (3, 2),
                (10, 0),
                (8, 1),
                (0x23, 1),
                (10, u8::from(ack)),
                (10, 0),
                (10, 0),
            ] {
                fake.script.push_back(vec![report(c, v)]);
            }
            let generation = state.generation;
            let result = Session {
                device: &mut fake,
                state: &mut state,
            }
            .change(Change::MicMute(true), generation)
            .unwrap();
            assert_eq!(result.is_ok(), ack);
            assert_eq!(fake.sent.iter().filter(|b| b[2] == 0x15).count(), 1);
            assert_eq!(fake.sent[3][3], 1);
        }
    }
    #[test]
    fn removed_boom_prevents_unmute() {
        let mut fake = Fake::default();
        let mut state = crate::demo();
        state.headset.muted = Some(true);
        for (c, v) in [(3, 2), (10, 1), (8, 0)] {
            fake.script.push_back(vec![report(c, v)]);
        }
        let generation = state.generation;
        assert!(
            Session {
                device: &mut fake,
                state: &mut state
            }
            .change(Change::MicMute(false), generation)
            .unwrap()
            .is_err()
        );
        assert!(fake.sent.iter().all(|b| b[2] != 0x15));
    }

    #[test]
    fn mute_during_mixer_read_blocks_mic_volume() {
        let mut fake = Fake::default();
        let mut state = crate::demo();
        fake.script.push_back(vec![report(3, 2)]);
        fake.script.push_back(vec![report(8, 1)]);
        fake.script.push_back(vec![report(10, 0), report(0x23, 1)]);
        let g = state.generation;
        assert!(
            Session {
                device: &mut fake,
                state: &mut state
            }
            .check_mixer(true, g)
            .unwrap()
        );
        assert_eq!(state.headset.muted, Some(true));
        assert!(
            crate::Mixer::demo()
                .validate(crate::Mix::Input(50), "2", g, &state)
                .is_err()
        );
    }
}
