//! Notices charging by the battery level.
//!
//! While it is switched on, a real Nova 5 keeps saying "on battery" even when
//! it is charging. Its level does climb, by 3 or 4 percent every minute or two,
//! and a battery that is in use only ever goes down.

use crate::protocol::{Power, Radio};
use crate::session::Link;

/// A smaller rise could be the reading wobbling.
const RISE: u8 = 2;
/// Charging has stopped once the level stays below its peak for this many
/// readings in a row,
const FALLING_READINGS: u8 = 3;
/// or has not climbed for this long, unless the battery is nearly full.
const STUCK_MS: u64 = 20 * 60_000;
const NEARLY_FULL: u8 = 95;

#[derive(Clone, Copy)]
pub struct Charge {
    watching: bool,
    charging: bool,
    /// Lowest level since watching began; highest while charging.
    mark: u8,
    climbed_at: u64,
    falling: u8,
}

impl Charge {
    pub const fn new() -> Self {
        Charge {
            watching: false,
            charging: false,
            mark: 0,
            climbed_at: 0,
            falling: 0,
        }
    }

    /// Corrects a fresh reading.
    pub fn correct(&mut self, link: Link, now: u64) -> Link {
        let Link::Dongle(Radio::Connected {
            battery,
            power: Power::Battery,
        }) = link
        else {
            // Away, or the headset does say that it is charging.
            *self = Self::new();
            return link;
        };
        if !self.watching {
            *self = Charge {
                watching: true,
                mark: battery,
                ..Self::new()
            };
        } else if self.charging {
            if battery > self.mark {
                self.mark = battery;
                self.climbed_at = now;
            }
            self.falling = if battery < self.mark {
                self.falling + 1
            } else {
                0
            };
            let stuck = battery < NEARLY_FULL && now - self.climbed_at > STUCK_MS;
            if stuck || self.falling >= FALLING_READINGS {
                self.charging = false;
                self.mark = battery;
            }
        } else if battery >= self.mark.saturating_add(RISE) {
            self.charging = true;
            self.mark = battery;
            self.climbed_at = now;
            self.falling = 0;
        } else {
            self.mark = self.mark.min(battery);
        }
        if !self.charging {
            return link;
        }
        Link::Dongle(Radio::Connected {
            battery,
            power: Power::Charging,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECK: u64 = 10_000;

    fn on(battery: u8, power: Power) -> Link {
        Link::Dongle(Radio::Connected { battery, power })
    }

    /// Feeds levels 10 s apart; returns which were taken as charging.
    fn charging(charge: &mut Charge, levels: &[u8]) -> Vec<bool> {
        let start = charge.climbed_at;
        levels
            .iter()
            .enumerate()
            .map(|(i, &level)| {
                let now = start + i as u64 * CHECK;
                charge.correct(on(level, Power::Battery), now) == on(level, Power::Charging)
            })
            .collect()
    }

    #[test]
    fn the_real_charge_that_said_on_battery() {
        // Recorded from a Nova 5 that was switched on and charging.
        let seen = charging(&mut Charge::new(), &[23, 23, 26, 26, 30, 30, 34, 41]);
        assert_eq!(seen, [false, false, true, true, true, true, true, true]);
    }

    #[test]
    fn use_and_wobble_are_not_charging() {
        let seen = charging(&mut Charge::new(), &[25, 24, 25, 24, 23, 24, 23, 22]);
        assert_eq!(seen, [false; 8]);
    }

    #[test]
    fn stops_when_the_level_keeps_falling() {
        let mut charge = Charge::new();
        let seen = charging(&mut charge, &[50, 53, 52, 53, 52, 52, 52, 52]);
        assert_eq!(
            seen,
            [false, true, true, true, true, true, false, false],
            "one low reading is not the end"
        );
    }

    #[test]
    fn stops_when_nothing_happens_for_long_unless_nearly_full() {
        for (level, still) in [(60, false), (97, true)] {
            let mut charge = Charge::new();
            charging(&mut charge, &[level - 3, level]);
            let later = charge.correct(on(level, Power::Battery), CHECK + STUCK_MS + 1);
            assert_eq!(later == on(level, Power::Charging), still);
        }
    }

    #[test]
    fn being_away_starts_over() {
        let mut charge = Charge::new();
        charging(&mut charge, &[50]);
        charge.correct(Link::Dongle(Radio::HeadsetOff), 0);
        // Charged while switched off: a higher level, but no rise seen.
        assert_eq!(charging(&mut charge, &[80, 80]), [false, false]);
    }

    #[test]
    fn believes_a_headset_that_says_so_itself() {
        for power in [Power::Charging, Power::PluggedIn, Power::Unknown] {
            assert_eq!(Charge::new().correct(on(40, power), 0), on(40, power));
        }
    }
}
