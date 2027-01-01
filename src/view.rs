//! Wording.

use crate::alerts::Notice;
use crate::lang::words;
use crate::protocol::{Power, Radio, Setting};
use crate::session::Link;
use crate::update::Version;

/// A short UTF-16 string on the stack, always zero-terminated.
#[derive(Clone, Copy)]
pub struct Text {
    units: [u16; Text::CAPACITY],
    len: usize,
}

impl Text {
    const CAPACITY: usize = 128;

    pub fn new(s: &str) -> Self {
        Text {
            units: [0; Self::CAPACITY],
            len: 0,
        }
        .str(s)
    }

    pub fn str(mut self, s: &str) -> Self {
        for unit in s.encode_utf16() {
            if self.len + 1 < Self::CAPACITY {
                self.units[self.len] = unit;
                self.len += 1;
            }
        }
        self
    }

    /// A phrase with a number in place of "{}".
    pub fn fill(phrase: &str, n: u16) -> Self {
        match phrase.split_once("{}") {
            Some((before, after)) => Text::new(before).number(n).str(after),
            None => Text::new(phrase),
        }
    }

    pub fn number(self, n: u16) -> Self {
        let mut digits = [0u8; 5];
        let mut at = digits.len();
        let mut rest = n;
        loop {
            at -= 1;
            digits[at] = b'0' + (rest % 10) as u8;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        self.str(core::str::from_utf8(&digits[at..]).unwrap_or(""))
    }

    pub fn units(&self) -> &[u16] {
        &self.units[..self.len]
    }

    /// Copies into a fixed Windows field, cutting to fit.
    pub fn copy_to(&self, field: &mut [u16]) {
        let len = self.len.min(field.len() - 1);
        field[..len].copy_from_slice(&self.units[..len]);
        field[len] = 0;
    }
}

/// Such as "NovaGlance 1.2.3".
pub fn version(version: Version) -> Text {
    let [major, minor, patch] = version.parts();
    let text = Text::new("NovaGlance ").number(major.into()).str(".");
    text.number(minor.into()).str(".").number(patch.into())
}

pub fn power(power: Power) -> &'static str {
    match power {
        Power::Charging => words().charging,
        Power::PluggedIn => words().plugged_in,
        Power::Battery => words().on_battery,
        Power::Unknown => words().connected,
    }
}

/// Headline and advice for every state without a battery level.
pub fn problem(link: Link) -> (&'static str, &'static str) {
    let w = words();
    match link {
        Link::Starting | Link::Dongle(Radio::Connected { .. }) => (w.looking, w.moment),
        Link::NoDongle => (w.no_dongle, w.no_dongle_tip),
        Link::NoAnswer => (w.no_answer, w.no_answer_tip),
        Link::Dongle(Radio::NotPaired) => (w.not_paired, w.not_paired_tip),
        Link::Dongle(Radio::HeadsetOff) => (w.is_off, w.is_off_tip),
    }
}

/// Headline and detail of a popup.
pub fn notice(notice: Notice) -> (Text, Text) {
    let w = words();
    let (headline, detail) = match notice {
        Notice::Connected(n) => (w.joined, Text::fill(w.left, n.into())),
        Notice::Away(Link::Dongle(Radio::HeadsetOff)) => (w.away, Text::new(w.away_off)),
        Notice::Away(link) => (w.away, Text::new(problem(link).0)),
        Notice::Low(n) => (w.low_title, Text::fill(w.low_tip, n.into())),
        Notice::Charging(n) => (w.charging_title, Text::fill(w.charged, n.into())),
        Notice::Unplugged(n) => (w.stopped, Text::fill(w.charged, n.into())),
        Notice::Enough(n) => {
            return (Text::fill(w.charged, n.into()), Text::new(w.enough_tip));
        }
        Notice::Full => (w.full, Text::new(w.full_tip)),
        Notice::Sidetone => (w.sidetone, Text::new(w.sidetone_tip)),
        Notice::Update(new) => (w.update, version(new)),
        Notice::UpToDate => (w.latest, version(Version::CURRENT)),
        Notice::NotChecked => (w.check_failed, Text::new(w.later)),
    };
    (Text::new(headline), detail)
}

pub fn tooltip(link: Link) -> Text {
    let name = Text::new("Nova 5: ");
    match link {
        Link::Dongle(Radio::Connected {
            battery,
            power: state,
        }) => name.number(battery.into()).str("% · ").str(power(state)),
        other => name.str(problem(other).0),
    }
}

pub fn label(setting: Setting) -> &'static str {
    let w = words();
    match setting {
        Setting::Microphone => w.mic,
        Setting::Sidetone => w.sidetone,
        Setting::AutoOff => w.auto_off,
        Setting::MuteLight => w.mute_light,
        Setting::Wireless => w.wireless,
        Setting::Limiter => w.limiter,
    }
}

pub fn value(setting: Setting, value: u8) -> Text {
    let w = words();
    let number = Text::new("").number(value.into());
    match (setting, value) {
        (Setting::Microphone, _) => number.str(" / 15"),
        (Setting::AutoOff, 0) => Text::new(w.never),
        (Setting::AutoOff, _) => Text::fill(w.minutes, value.into()),
        (Setting::Wireless, 0) => Text::new(w.range),
        (Setting::Wireless, _) => Text::new(w.speed),
        (_, 0) => Text::new(w.off),
        (Setting::Sidetone, _) => number.str(" / 10"),
        (Setting::MuteLight, 1) => Text::new(w.low),
        (Setting::MuteLight, 4) => Text::new(w.mid),
        (Setting::MuteLight, _) => Text::new(w.high),
        // Shown as a switch, which needs no word.
        (Setting::Limiter, _) => Text::new(""),
    }
}

/// What a choice means, where its name alone does not say.
pub fn hint(setting: Setting, value: u8) -> Option<&'static str> {
    match (setting, value) {
        (Setting::Wireless, 0) => Some(words().range_hint),
        (Setting::Wireless, _) => Some(words().speed_hint),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(battery: u8, power: Power) -> Link {
        Link::Dongle(Radio::Connected { battery, power })
    }

    fn s(t: Text) -> String {
        String::from_utf16(t.units()).unwrap()
    }

    #[test]
    fn tooltips() {
        let tip = |link| s(tooltip(link));
        assert_eq!(tip(on(25, Power::Battery)), "Nova 5: 25% · On battery");
        assert_eq!(tip(on(100, Power::Charging)), "Nova 5: 100% · Charging");
        assert_eq!(tip(Link::NoDongle), "Nova 5: Dongle not plugged in");
        assert_eq!(
            tip(Link::Dongle(Radio::HeadsetOff)),
            "Nova 5: Headset is off"
        );
    }

    #[test]
    fn values() {
        let words = |x: Setting| {
            x.values()
                .iter()
                .map(|&v| s(value(x, v)))
                .collect::<Vec<_>>()
        };
        assert_eq!(words(Setting::MuteLight), ["Off", "Low", "Mid", "High"]);
        assert_eq!(words(Setting::Wireless), ["Range", "Speed"]);
        assert_eq!(words(Setting::AutoOff)[..2], ["Never", "1 min"]);
        assert_eq!(words(Setting::Sidetone)[..2], ["Off", "1 / 10"]);
        assert_eq!(words(Setting::Microphone)[15], "15 / 15");
        assert_eq!(s(Text::new("").number(65535)), "65535");
    }

    #[test]
    fn long_text_is_cut_and_stays_terminated() {
        let t = Text::new(&"x".repeat(500));
        assert_eq!(t.units().len(), 127);
        let mut field = [7u16; 8];
        t.copy_to(&mut field);
        assert_eq!((field[6], field[7]), (b'x' as u16, 0));
    }

    #[test]
    fn no_phrase_in_any_language_is_cut() {
        for language in crate::lang::ALL {
            let w = &language.words;
            for tip in [
                w.no_dongle_tip,
                w.no_answer_tip,
                w.not_paired_tip,
                w.earlier,
            ] {
                assert!(tip.encode_utf16().count() < 125, "{}: {tip}", language.tag);
            }
        }
    }

    #[test]
    fn notices() {
        let words = |n| {
            let (headline, detail) = notice(n);
            format!("{}: {}", s(headline), s(detail))
        };
        assert_eq!(words(Notice::Connected(70)), "Headset connected: 70% left");
        assert_eq!(
            words(Notice::Low(20)),
            "Headset battery is low: 20% left. Charge it soon."
        );
        assert_eq!(
            words(Notice::Enough(84)),
            "84% charged: Unplug it now to help the battery last."
        );
        assert_eq!(
            words(Notice::Charging(31)),
            "Headset is charging: 31% charged"
        );
        assert_eq!(
            words(Notice::Away(Link::NoDongle)),
            "Headset disconnected: Dongle not plugged in"
        );
    }
}
