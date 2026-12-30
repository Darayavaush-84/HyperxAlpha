//! Compact local discharge statistics. Never infer charge from the raw voltage.
use crate::{Snapshot, Status, i18n::Language};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alerts {
    pub early: bool,
    pub low: bool,
    pub critical: bool,
    pub full: bool,
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            early: false,
            low: true,
            critical: false,
            full: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Low(u8),
    Full,
}
impl Notice {
    pub fn body(self, language: Language) -> String {
        match self {
            Self::Low(n) => language
                .text("notify_low")
                .replace("{level}", &n.to_string()),
            Self::Full => language.text("notify_full").to_owned(),
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Ledger {
    seconds: u64,
    points: u32,
    warned: u8,
    full_sent: bool,
}

impl Ledger {
    pub(crate) fn restore_alerts(&mut self, before: &Self) {
        self.warned = before.warned;
        self.full_sent = before.full_sent;
    }
    pub fn valid(&self) -> bool {
        self.seconds <= 3600 * 24 * 365 && self.points <= 100 && self.warned < 8
    }
    // A conservative minimum. An uninterrupted connected interval is required
    // for every delta, but separate sessions can contribute observations.
    fn remaining(&self, battery: u8) -> Option<u32> {
        if self.points < 5 || self.seconds < 5 * 3600 {
            return None;
        }
        let seconds_per_point = self.seconds / u64::from(self.points);
        if !(10 * 60..=6 * 3600).contains(&seconds_per_point) {
            return None;
        }
        Some(((seconds_per_point * u64::from(battery) + 1800) / 3600) as u32)
    }

    fn tally(&mut self, delta: u64, drop: u8) {
        if self.points >= 40 || self.seconds > 3600 * 24 * 30 {
            self.seconds /= 2;
            self.points /= 2;
        }
        self.seconds += delta;
        self.points += u32::from(drop);
    }
    fn notify(
        &mut self,
        n: u8,
        charging: bool,
        pref: Alerts,
        observed_charge: bool,
    ) -> Option<Notice> {
        let levels = [
            (20, 1, pref.early),
            (10, 2, pref.low),
            (5, 4, pref.critical),
        ];
        for (threshold, mask, _) in levels {
            if n > threshold + 2 {
                self.warned &= !mask;
            }
        }
        if n < 97 {
            self.full_sent = false;
        }
        if charging {
            if n == 100 && !self.full_sent && observed_charge && pref.full {
                self.full_sent = true;
                return Some(Notice::Full);
            }
            return None;
        }
        let mut send = false;
        for (threshold, mask, enabled) in levels {
            if n <= threshold && enabled && self.warned & mask == 0 {
                send = true;
                self.warned |= mask;
            }
        }
        send.then_some(Notice::Low(n))
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    time: u64,
    generation: u64,
    n: u8,
    charging: bool,
}

#[derive(Default, Debug)]
pub struct Battery {
    pub ledger: Ledger,
    last: Option<Sample>,
    // Lowest value observed within the current session filters out 1% bounce.
    floor: u8,
    saw_charge: bool,
}

impl Battery {
    pub fn new(ledger: Ledger) -> Self {
        Self {
            ledger,
            ..Default::default()
        }
    }
    pub fn reset_history(&mut self) {
        self.ledger.seconds = 0;
        self.ledger.points = 0;
        self.last = None;
    }
    pub fn hours(&self) -> Option<u32> {
        let s = self.last?;
        if s.charging {
            return None;
        }
        self.ledger.remaining(s.n)
    }
    pub fn observe(&mut self, s: &Snapshot, alerts: Alerts, now: u64) -> Option<Notice> {
        let (Status::Connected, Some(n @ 0..=100), Some(charging)) =
            (s.status, s.headset.battery, s.headset.charging)
        else {
            self.last = None;
            self.saw_charge = false;
            return None;
        };
        // The firmware may stop charging while the data cable remains attached.
        let charging = charging || s.cable.is_some();
        let previous = self.last.replace(Sample {
            time: now,
            generation: s.generation,
            n,
            charging,
        });
        // Periodic reads are 30 s apart. Ignore standby, radio gaps, clocks
        // going backwards and unsupported jumps, including changes while off.
        let prior = previous.filter(|p| {
            p.generation == s.generation && (p.time..=p.time.saturating_add(100)).contains(&now)
        });
        if prior.is_none() || !charging {
            self.saw_charge = false;
        }
        if charging && n < 100 {
            self.saw_charge = true;
        }
        if let Some(p) = prior
            && !charging
            && !p.charging
            && p.n.abs_diff(n) <= 2
            && n <= self.floor.saturating_add(1)
        {
            self.ledger
                .tally(now - p.time, self.floor.saturating_sub(n));
            self.floor = self.floor.min(n);
        } else {
            self.floor = n;
        }
        self.ledger.notify(n, charging, alerts, self.saw_charge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(n: u8, charging: bool) -> Snapshot {
        let mut s = crate::demo();
        s.headset.battery = Some(n);
        s.headset.charging = Some(charging);
        s
    }
    #[test]
    fn one_alert_across_bounce_restart_and_radio_gaps() {
        let mut b = Battery::default();
        let a = Alerts::default();
        assert_eq!(b.observe(&sample(10, false), a, 0), Some(Notice::Low(10)));
        b.observe(&Snapshot::default(), a, 5);
        let mut b =
            Battery::new(serde_json::from_str(&serde_json::to_string(&b.ledger).unwrap()).unwrap());
        for n in [10, 11, 10, 9, 6, 5, 3, 1, 0] {
            assert_eq!(b.observe(&sample(n, false), a, 20), None);
        }
        assert_eq!(b.observe(&sample(9, true), a, 50), None);
        assert_eq!(b.observe(&sample(23, true), a, 80), None);
        assert_eq!(b.observe(&sample(9, false), a, 200), Some(Notice::Low(9)));
    }
    #[test]
    fn unknown_or_charging_never_triggers_low_and_full_needs_a_transition() {
        let mut b = Battery::default();
        let a = Alerts {
            early: true,
            critical: true,
            full: true,
            ..Default::default()
        };
        let mut unknown = sample(4, false);
        unknown.headset.charging = None;
        assert_eq!(b.observe(&unknown, a, 1), None);
        assert_eq!(b.observe(&sample(100, true), a, 2), None);
        assert_eq!(b.observe(&sample(4, true), a, 3), None);
        assert_eq!(b.observe(&sample(100, true), a, 33), Some(Notice::Full));
        assert_eq!(b.observe(&sample(100, true), a, 63), None);
        assert_eq!(b.observe(&sample(4, false), a, 93), Some(Notice::Low(4)));
        assert_eq!(b.observe(&sample(4, false), a, 123), None);
    }
    #[test]
    fn learns_only_across_connected_discharging_intervals() {
        let mut b = Battery::default();
        let a = Alerts::default();
        for i in 0..=600u64 {
            b.observe(&sample(75 - (i / 120) as u8, false), a, i * 30);
            if i < 600 {
                assert!(b.hours().is_none());
            }
        }
        assert_eq!(b.hours(), Some(70));
        let before = b.ledger.seconds;
        b.observe(&sample(45, false), a, 90000);
        b.observe(&sample(44, true), a, 90030);
        assert_eq!(b.hours(), None);
        b.observe(&sample(43, false), a, 90060);
        b.observe(&sample(25, false), a, 90090);
        assert_eq!(b.ledger.seconds, before);
        assert_eq!(b.ledger.points, 5);
        b.reset_history();
        assert_eq!(b.hours(), None);
    }

    #[test]
    fn wired_idle_does_not_count_as_discharge() {
        let mut b = Battery::default();
        let a = Alerts::default();
        let mut s = sample(9, false);
        s.cable = Some(crate::Cable {
            product: "03f0:0b8d".into(),
            revision: None,
        });
        for t in (0..=300).step_by(30) {
            assert_eq!(b.observe(&s, a, t), None);
        }
        assert_eq!(b.ledger.seconds, 0);
        s.cable = None;
        assert_eq!(b.observe(&s, a, 330), Some(Notice::Low(9)));
        assert_eq!(b.ledger.seconds, 0);
    }
    #[test]
    fn failed_delivery_can_be_retried_without_rewinding_usage() {
        let mut b = Battery::default();
        let a = Alerts::default();
        b.observe(&sample(11, false), a, 0);
        let before = b.ledger.clone();
        assert_eq!(b.observe(&sample(10, false), a, 30), Some(Notice::Low(10)));
        b.ledger.restore_alerts(&before);
        assert_eq!(b.observe(&sample(10, false), a, 60), Some(Notice::Low(10)));
        assert_eq!(b.observe(&sample(10, false), a, 90), None);
        assert_eq!((b.ledger.seconds, b.ledger.points), (90, 1));
    }
}
