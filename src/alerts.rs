//! Decides what is worth a notification.

use crate::protocol::{Power, Radio, Setting};
use crate::session::Link;
use crate::update::Version;

pub const LOW: u8 = 20;
const LOW_AGAIN_ABOVE: u8 = 25;
/// Stopping here is easier on the battery than always charging fully.
pub const ENOUGH: u8 = 80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Notice {
    Connected(u8),
    Away(Link),
    Low(u8),
    Charging(u8),
    Unplugged(u8),
    Enough(u8),
    Full,
    /// Sidetone was switched on, which can howl.
    Sidetone,
    /// There is a newer version of this program.
    Update(Version),
    UpToDate,
    /// Could not find out whether there is a newer version.
    NotChecked,
}

impl Notice {
    /// What to say about a changed setting.
    pub fn about(setting: Setting, before: Option<u8>, value: u8) -> Option<Self> {
        let howls = setting == Setting::Sidetone && before == Some(0) && value > 0;
        howls.then_some(Notice::Sidetone)
    }

    /// Whether it is about the program, not the headset.
    pub fn is_update(self) -> bool {
        matches!(
            self,
            Notice::Update(_) | Notice::UpToDate | Notice::NotChecked
        )
    }
}

/// Remembers what was already said, so nothing is said twice.
#[derive(Clone, Copy)]
pub struct Alerts {
    /// `None` until the headset has been seen once.
    plugged_in: Option<bool>,
    low: bool,
    enough: bool,
    full: bool,
}

impl Alerts {
    pub const fn new() -> Self {
        Alerts {
            plugged_in: None,
            low: false,
            enough: false,
            full: false,
        }
    }

    /// Everything to say about a change, in order. `true` means aloud.
    pub fn changed(&mut self, before: Link, now: Link) -> [Option<(Notice, bool)>; 2] {
        let connected = |link| matches!(link, Link::Dongle(Radio::Connected { .. }));
        let first = match now {
            Link::Dongle(Radio::Connected { battery, .. }) => {
                let news = !connected(before) && before != Link::Starting;
                news.then_some((Notice::Connected(battery), true))
            }
            // At the start it is no news, but it explains the missing icon.
            _ if before == Link::Starting => Some((Notice::Away(now), false)),
            _ => connected(before).then_some((Notice::Away(now), true)),
        };
        [first, self.update(now).map(|notice| (notice, true))]
    }

    /// Takes the latest state and returns the one thing to say about it.
    fn update(&mut self, link: Link) -> Option<Notice> {
        let Link::Dongle(Radio::Connected { battery, power }) = link else {
            // It may be plugged in or unplugged while away, so that is no news.
            self.plugged_in = None;
            return None;
        };
        let plugged_in = match power {
            Power::Charging | Power::PluggedIn => true,
            Power::Battery => false,
            Power::Unknown => self.plugged_in.unwrap_or(false),
        };
        let before = self.plugged_in.replace(plugged_in);

        if plugged_in {
            self.low = false;
            let started = before == Some(false);
            if battery == 100 && !self.full {
                (self.full, self.enough) = (true, true);
                return Some(Notice::Full);
            }
            if battery >= ENOUGH && !self.enough {
                self.enough = true;
                // Plugging in above 80% is a choice; no need to argue.
                if !started {
                    return Some(Notice::Enough(battery));
                }
            }
            return started.then_some(Notice::Charging(battery));
        }

        (self.enough, self.full) = (false, false);
        if battery > LOW_AGAIN_ABOVE {
            self.low = false;
        }
        if battery <= LOW && !self.low {
            self.low = true;
            return Some(Notice::Low(battery));
        }
        (before == Some(true)).then_some(Notice::Unplugged(battery))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Power::{Battery, Charging, PluggedIn, Unknown};

    /// Feeds a series of readings; returns what was said at each.
    fn say(readings: &[(u8, Power)]) -> Vec<Option<Notice>> {
        let mut alerts = Alerts::new();
        readings
            .iter()
            .map(|&(battery, power)| {
                alerts.update(Link::Dongle(Radio::Connected { battery, power }))
            })
            .collect()
    }

    #[test]
    fn warns_when_sidetone_is_switched_on() {
        let about = |before, value| Notice::about(Setting::Sidetone, before, value);
        assert_eq!(about(Some(0), 1), Some(Notice::Sidetone));
        assert_eq!(about(Some(1), 2), None);
        assert_eq!(about(Some(1), 0), None);
        assert_eq!(about(None, 1), None);
        assert_eq!(Notice::about(Setting::Limiter, Some(0), 1), None);
    }

    #[test]
    fn low_is_said_once_while_wobbling() {
        let said = say(&[21, 20, 19, 21, 20].map(|b| (b, Battery)));
        assert_eq!(said, [None, Some(Notice::Low(20)), None, None, None]);
    }

    #[test]
    fn recovering_allows_another_low() {
        let said = say(&[(20, Battery), (26, Battery), (20, Battery)]);
        assert_eq!(said, [Some(Notice::Low(20)), None, Some(Notice::Low(20))]);
    }

    #[test]
    fn a_whole_charge() {
        let said = say(&[
            (30, Battery),
            (30, Charging),
            (79, Charging),
            (80, Charging),
            (81, Charging),
            (100, Charging),
            (100, PluggedIn),
            (100, Battery),
        ]);
        let want = [
            None,
            Some(Notice::Charging(30)),
            None,
            Some(Notice::Enough(80)),
            None,
            Some(Notice::Full),
            None,
            Some(Notice::Unplugged(100)),
        ];
        assert_eq!(said, want);
    }

    #[test]
    fn eighty_is_said_even_if_the_exact_reading_was_missed() {
        let said = say(&[(70, Battery), (71, Charging), (84, Charging)]);
        assert_eq!(said[2], Some(Notice::Enough(84)));
    }

    #[test]
    fn plugging_in_above_eighty_is_not_argued_with() {
        let said = say(&[(90, Battery), (90, Charging), (91, Charging)]);
        assert_eq!(said, [None, Some(Notice::Charging(90)), None]);
    }

    #[test]
    fn starting_the_app_while_charging_is_not_news() {
        assert_eq!(say(&[(50, Charging), (51, Charging)]), [None, None]);
        assert_eq!(say(&[(85, Charging)]), [Some(Notice::Enough(85))]);
    }

    #[test]
    fn every_charge_gets_its_own_messages() {
        let once = [(50, Battery), (50, Charging), (80, Charging), (80, Battery)];
        let said = say(&[once, once].concat());
        assert_eq!(said[2], said[6]);
        assert_eq!(said[6], Some(Notice::Enough(80)));
    }

    #[test]
    fn unplugging_while_low_says_low() {
        let said = say(&[(10, Charging), (10, Battery)]);
        assert_eq!(said, [None, Some(Notice::Low(10))]);
    }

    #[test]
    fn an_unknown_power_state_is_not_a_change() {
        let said = say(&[(50, Charging), (50, Unknown), (50, Charging)]);
        assert_eq!(said, [None; 3]);
    }

    #[test]
    fn switching_the_headset_off_and_on_repeats_nothing() {
        let mut alerts = Alerts::new();
        let low = Link::Dongle(Radio::Connected {
            battery: 15,
            power: Battery,
        });
        assert_eq!(alerts.update(low), Some(Notice::Low(15)));
        assert_eq!(alerts.update(Link::Dongle(Radio::HeadsetOff)), None);
        assert_eq!(alerts.update(low), None);
    }

    #[test]
    fn tells_of_coming_and_going() {
        let off = Link::Dongle(Radio::HeadsetOff);
        let on = |battery| {
            let power = Power::Battery;
            Link::Dongle(Radio::Connected { battery, power })
        };
        let changed = |before, now| Alerts::new().changed(before, now);
        assert_eq!(changed(Link::Starting, on(50)), [None, None]);
        assert_eq!(changed(on(50), on(49)), [None, None]);
        assert_eq!(changed(off, Link::NoDongle), [None, None]);
        let quiet = Some((Notice::Away(off), false));
        assert_eq!(changed(Link::Starting, off), [quiet, None]);
        assert_eq!(
            changed(on(50), off),
            [Some((Notice::Away(off), true)), None]
        );
        let joined = Some((Notice::Connected(9), true));
        assert_eq!(changed(off, on(9)), [joined, Some((Notice::Low(9), true))]);
    }

    #[test]
    fn coming_back_does_not_mean_unplugged() {
        let on = |power| Link::Dongle(Radio::Connected { battery: 60, power });
        let mut alerts = Alerts::new();
        alerts.update(on(Power::Battery));
        let charging = alerts.update(on(Power::Charging));
        assert_eq!(charging, Some(Notice::Charging(60)));
        assert_eq!(alerts.update(Link::Dongle(Radio::HeadsetOff)), None);
        assert_eq!(alerts.update(on(Power::Battery)), None);
        let charging = alerts.update(on(Power::Charging));
        assert_eq!(charging, Some(Notice::Charging(60)));
    }
}
