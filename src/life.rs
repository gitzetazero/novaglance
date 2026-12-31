//! How long the battery really lasts, measured by watching it drain.
//!
//! The headset reports no health or capacity, so none is claimed. This only
//! counts time and percent that were both observed.

use crate::lang::words;
use crate::protocol::{Power, Radio};
use crate::session::Link;
use crate::view::Text;

/// Less than this says too little about a full charge. The wording in
/// `lang/*.txt` names it as well.
const ENOUGH_PERCENT: u16 = 20;
/// Longer without a reading, and the time in between is not counted.
const GAP_MS: u64 = 30_000;
const KEPT: usize = 8;

/// Observed use: `percent` of the battery lasted `seconds`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Use {
    percent: u16,
    seconds: u32,
}

const NOTHING: Use = Use {
    percent: 0,
    seconds: 0,
};

impl Use {
    fn is_enough(self) -> bool {
        self.percent >= ENOUGH_PERCENT
    }

    /// Hours a full charge would last at this rate, rounded.
    fn hours(self) -> u16 {
        let full = self.seconds as u64 * 100 / self.percent.max(1) as u64;
        ((full + 1_800) / 3_600).min(999) as u16
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Life {
    current: Use,
    /// Finished measurements, newest first.
    earlier: [Use; KEPT],
    /// Level and time of the last reading, while watching without a gap.
    last: Option<(u8, u64)>,
    /// Time at the current level. Only counted if its start was seen too.
    at_level_ms: u64,
    saw_start: bool,
}

pub const SAVED_LEN: usize = 1 + 6 * (KEPT + 1);
const VERSION: u8 = 1;

impl Life {
    pub const fn new() -> Self {
        Life {
            current: NOTHING,
            earlier: [NOTHING; KEPT],
            last: None,
            at_level_ms: 0,
            saw_start: false,
        }
    }

    /// Takes a fresh reading. Returns true when there is something to save.
    pub fn observe(&mut self, link: Link, now: u64) -> bool {
        let Link::Dongle(Radio::Connected { battery, power }) = link else {
            self.last = None;
            return false;
        };
        if power != Power::Battery {
            self.last = None;
            // A charge ends a measurement, unless it is still too short.
            if matches!(power, Power::Charging | Power::PluggedIn) && self.current.is_enough() {
                self.earlier.rotate_right(1);
                self.earlier[0] = self.current;
                self.current = NOTHING;
                return true;
            }
            return false;
        }
        let watched = self
            .last
            .replace((battery, now))
            .filter(|&(level, at)| battery <= level && now - at <= GAP_MS);
        let Some((level, at)) = watched else {
            self.at_level_ms = 0;
            self.saw_start = false;
            return false;
        };
        self.at_level_ms += now - at;
        if battery == level {
            return false;
        }
        let counted = self.saw_start;
        if counted {
            self.current.percent += (level - battery) as u16;
            self.current.seconds += (self.at_level_ms / 1_000) as u32;
        }
        self.at_level_ms = 0;
        self.saw_start = true;
        counted
    }

    /// The finding, and what it is based on.
    pub fn describe(&self) -> (Text, Text) {
        let w = words();
        let kept = self.earlier.iter().filter(|u| u.percent > 0).count();
        let (latest, before) = if self.current.is_enough() {
            (self.current, &self.earlier[..kept])
        } else if kept > 0 {
            (self.earlier[0], &self.earlier[1..kept])
        } else {
            let basis = Text::fill(w.watched, self.current.percent);
            return (Text::new(w.learning), basis);
        };
        let hours = Text::fill(w.hours, latest.hours());
        if before.is_empty() {
            return (hours, Text::fill(w.based, latest.percent));
        }
        let total = before.iter().fold(NOTHING, |sum, u| Use {
            percent: sum.percent.saturating_add(u.percent),
            seconds: sum.seconds.saturating_add(u.seconds),
        });
        (hours, Text::fill(w.earlier, total.hours()))
    }

    pub fn save(&self) -> [u8; SAVED_LEN] {
        let mut out = [VERSION; SAVED_LEN];
        let all = core::iter::once(&self.current).chain(&self.earlier);
        for (part, used) in out[1..].as_chunks_mut::<6>().0.iter_mut().zip(all) {
            part[..2].copy_from_slice(&used.percent.to_le_bytes());
            part[2..].copy_from_slice(&used.seconds.to_le_bytes());
        }
        out
    }

    pub fn load(saved: &[u8; SAVED_LEN]) -> Self {
        let mut life = Life::new();
        if saved[0] == VERSION {
            let all = core::iter::once(&mut life.current).chain(&mut life.earlier);
            for (part, used) in saved[1..].as_chunks::<6>().0.iter().zip(all) {
                used.percent = u16::from_le_bytes([part[0], part[1]]);
                used.seconds = u32::from_le_bytes([part[2], part[3], part[4], part[5]]);
            }
        }
        life
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF_HOUR: u64 = 1_800_000;

    fn at(battery: u8, power: Power) -> Link {
        Link::Dongle(Radio::Connected { battery, power })
    }

    /// Drains from one level to another, checked every 10 s.
    fn drain(life: &mut Life, clock: &mut u64, from: u8, to: u8, ms_each: u64) {
        for level in (to..=from).rev() {
            for _ in 0..ms_each / 10_000 {
                life.observe(at(level, Power::Battery), *clock);
                *clock += 10_000;
            }
        }
    }

    fn words(life: &Life) -> (String, String) {
        let s = |t: Text| String::from_utf16(t.units()).unwrap();
        let (a, b) = life.describe();
        (s(a), s(b))
    }

    #[test]
    fn says_nothing_before_there_is_enough_data() {
        let (mut life, mut clock) = (Life::new(), 0);
        assert_eq!(words(&life).0, "Learning");
        drain(&mut life, &mut clock, 90, 80, HALF_HOUR);
        // The first level was not seen from its start, and the last not to its end.
        assert_eq!(words(&life).1, "Watched 9% of the 20% needed");
    }

    #[test]
    fn half_an_hour_per_percent_is_fifty_hours() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 90, 60, HALF_HOUR);
        let (hours, basis) = words(&life);
        assert_eq!(hours, "About 50 h");
        assert_eq!(basis, "Full charge, based on 29% of use");
    }

    #[test]
    fn time_away_is_not_counted() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 90, 75, HALF_HOUR);
        life.observe(Link::Dongle(Radio::HeadsetOff), clock);
        clock += 100 * HALF_HOUR;
        drain(&mut life, &mut clock, 70, 55, HALF_HOUR);
        clock += 100 * HALF_HOUR; // the PC slept
        drain(&mut life, &mut clock, 50, 40, HALF_HOUR);
        assert_eq!(words(&life).0, "About 50 h");
    }

    #[test]
    fn compares_with_earlier_charges() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 90, 60, HALF_HOUR);
        assert!(life.observe(at(60, Power::Charging), clock));
        assert!(!life.observe(at(61, Power::Charging), clock));
        assert_eq!(words(&life).0, "About 50 h");
        drain(&mut life, &mut clock, 90, 60, HALF_HOUR * 4 / 5);
        let want = (
            "About 40 h".into(),
            "Full charge; earlier ones about 50 h".into(),
        );
        assert_eq!(words(&life), want);
    }

    #[test]
    fn a_short_measurement_continues_after_a_charge() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 90, 78, HALF_HOUR);
        assert!(!life.observe(at(78, Power::Charging), clock));
        drain(&mut life, &mut clock, 90, 78, HALF_HOUR);
        assert_eq!(words(&life).0, "About 50 h");
    }

    #[test]
    fn a_level_that_rises_by_itself_is_not_counted() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 50, 49, HALF_HOUR);
        drain(&mut life, &mut clock, 52, 51, HALF_HOUR);
        assert_eq!(life.current, NOTHING);
    }

    #[test]
    fn survives_saving_and_ignores_damaged_data() {
        let (mut life, mut clock) = (Life::new(), 0);
        drain(&mut life, &mut clock, 90, 60, HALF_HOUR);
        life.observe(at(60, Power::Charging), clock);
        drain(&mut life, &mut clock, 90, 80, HALF_HOUR);
        let loaded = Life::load(&life.save());
        assert_eq!(loaded.current, life.current);
        assert_eq!(loaded.earlier, life.earlier);
        assert_eq!(Life::load(&[0; SAVED_LEN]), Life::new());
        words(&Life::load(&{
            let mut bad = [255; SAVED_LEN];
            bad[0] = VERSION;
            bad
        }));
    }
}
