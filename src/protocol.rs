//! What the dongle understands and says. No Windows calls here.
//!
//! Offsets count from the command byte. Replies carry stale bytes after their
//! own fields, so nothing beyond the documented offsets is ever read.

pub const REPORT_LEN: usize = 65;
pub type Report = [u8; REPORT_LEN];

/// Makes the headset keep its settings. Without it, a change is lost when the
/// headset is switched off.
pub const SAVE: Report = {
    let mut report = [0; REPORT_LEN];
    report[1] = 0x09;
    report
};

/// Questions. They change nothing on the headset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Query {
    Status = 0xB0,
    Audio = 0x20,
    Extras = 0xA0,
    Wireless = 0x36,
}

impl Query {
    pub const ALL: [Query; 4] = [Query::Status, Query::Audio, Query::Extras, Query::Wireless];

    pub fn report(self) -> Report {
        let mut report = [0; REPORT_LEN];
        report[1] = self as u8;
        report
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Charging,
    PluggedIn,
    Battery,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Radio {
    NotPaired,
    HeadsetOff,
    Connected { battery: u8, power: Power },
}

/// Decodes the reply to `Query::Status`. `None` means it made no sense.
pub fn status(frame: &[u8]) -> Option<Radio> {
    Some(match frame.get(1)? {
        0 | 1 => Radio::NotPaired,
        2 => Radio::HeadsetOff,
        3 => Radio::Connected {
            battery: *frame.get(3).filter(|&&percent| percent <= 100)?,
            power: match frame.get(4)? {
                1 => Power::Charging,
                2 => Power::PluggedIn,
                3 => Power::Battery,
                _ => Power::Unknown,
            },
        },
        _ => return None,
    })
}

/// Everything that can be changed, in the order it is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Setting {
    Microphone,
    Sidetone,
    AutoOff,
    MuteLight,
    Wireless,
    Limiter,
}

impl Setting {
    pub const COUNT: usize = 6;
    pub const ALL: [Setting; Self::COUNT] = [
        Setting::Microphone,
        Setting::Sidetone,
        Setting::AutoOff,
        Setting::MuteLight,
        Setting::Wireless,
        Setting::Limiter,
    ];

    /// The values on offer, lowest first. The headset takes sidetone up to 10,
    /// but with the mic pushed in and the volume up that howls painfully.
    pub const fn values(self) -> &'static [u8] {
        match self {
            Setting::Microphone => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            Setting::Sidetone => &[0, 1, 2, 3, 4, 5],
            Setting::AutoOff => &[0, 1, 5, 10, 15, 30, 45, 60, 75, 90],
            Setting::MuteLight => &[0, 1, 4, 10],
            Setting::Wireless | Setting::Limiter => &[0, 1],
        }
    }

    /// Which question brings its value back, and where in the reply.
    pub const fn source(self) -> (Query, usize) {
        match self {
            Setting::Microphone => (Query::Audio, 61),
            Setting::Sidetone => (Query::Audio, 62),
            Setting::Limiter => (Query::Audio, 63),
            Setting::AutoOff => (Query::Extras, 1),
            Setting::MuteLight => (Query::Extras, 2),
            Setting::Wireless => (Query::Wireless, 1),
        }
    }

    pub fn read(self, frame: &[u8]) -> Option<u8> {
        let value = *frame.get(self.source().1)?;
        let known = match self {
            // Other programs can set any number of minutes.
            Setting::AutoOff => value <= 90,
            // Louder than we offer, but it must not be hidden.
            Setting::Sidetone => value <= 10,
            _ => self.values().contains(&value),
        };
        known.then_some(value)
    }

    /// The position in `values` closest to `value`, from below.
    pub fn position(self, value: u8) -> usize {
        self.values().iter().rposition(|&v| v <= value).unwrap_or(0)
    }

    pub fn report(self, value: u8) -> Report {
        let mut report = [0; REPORT_LEN];
        report[1] = match self {
            Setting::Microphone => 0x37,
            Setting::Sidetone => 0x39,
            Setting::Limiter => 0x27,
            Setting::AutoOff => 0xA3,
            Setting::MuteLight => 0xAE,
            Setting::Wireless => 0x35,
        };
        report[2] = value;
        report
    }
}

#[cfg(test)]
pub mod samples {
    //! Replies captured from a real Arctis Nova 5 (1038:2232).
    use super::Query;

    fn bytes(hex: &str) -> Vec<u8> {
        let mut out: Vec<u8> = hex
            .split('-')
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        out.resize(64, 0);
        out
    }

    pub fn reply(query: Query) -> Vec<u8> {
        bytes(match query {
            Query::Status => "B0-03-02-19-03-00-00",
            Query::Audio => {
                "20-20-00-01-14-86-05-40-00-01-14-86-05-7D-00-01-14-86-05-FA-00-01-14-86-05-F4-01-01-14-86-05-E8-03-01-14-86-05-D0-07-01-14-86-05-A0-0F-01-14-86-05-40-1F-01-14-86-05-80-3E-01-14-86-05-0F-00-00"
            }
            Query::Extras => "A0-1E-0A-00-00-00-00-01-00-01-14-86-05-7D-00-01-14-86-05",
            Query::Wireless => "36-01-0A-00-00-00-00-01-00-01-14-86-05-7D-00-01-14-86-05",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_real_status() {
        let want = Radio::Connected {
            battery: 25,
            power: Power::Battery,
        };
        assert_eq!(status(&samples::reply(Query::Status)), Some(want));
    }

    #[test]
    fn reads_the_real_settings() {
        let read = Setting::ALL.map(|s| s.read(&samples::reply(s.source().0)));
        assert_eq!(read, [15, 0, 30, 10, 1, 0].map(Some));
    }

    #[test]
    fn radio_and_power_states() {
        let at = |radio, power| status(&[0xB0, radio, 0, 25, power]);
        assert_eq!(at(0, 3), Some(Radio::NotPaired));
        assert_eq!(at(1, 3), Some(Radio::NotPaired));
        assert_eq!(at(2, 0), Some(Radio::HeadsetOff));
        assert_eq!(at(9, 3), None);
        for (raw, power) in [
            (0, Power::Unknown),
            (1, Power::Charging),
            (2, Power::PluggedIn),
            (3, Power::Battery),
        ] {
            assert_eq!(at(3, raw), Some(Radio::Connected { battery: 25, power }));
        }
    }

    #[test]
    fn nonsense_is_refused_not_shown() {
        assert_eq!(status(&[0xB0, 3, 0, 101, 3]), None);
        assert_eq!(status(&[]), None);
        assert_eq!(status(&[0xB0, 3, 0]), None);
        for setting in Setting::ALL {
            assert_eq!(setting.read(&[]), None);
            assert_eq!(setting.read(&[255; 64]), None);
        }
        assert_eq!(Setting::MuteLight.read(&[0xA0, 30, 2]), None);
    }

    #[test]
    fn reports_match_what_the_headset_accepted() {
        assert_eq!(&Query::Status.report()[..3], &[0, 0xB0, 0]);
        let head = |s: Setting, v| <[u8; 4]>::try_from(&s.report(v)[..4]).unwrap();
        assert_eq!(head(Setting::Microphone, 14), [0, 0x37, 14, 0]);
        assert_eq!(head(Setting::Sidetone, 1), [0, 0x39, 1, 0]);
        assert_eq!(head(Setting::Limiter, 1), [0, 0x27, 1, 0]);
        assert_eq!(head(Setting::AutoOff, 45), [0, 0xA3, 45, 0]);
        assert_eq!(head(Setting::MuteLight, 4), [0, 0xAE, 4, 0]);
        assert_eq!(head(Setting::Wireless, 0), [0, 0x35, 0, 0]);
        assert_eq!(&SAVE[..3], &[0, 0x09, 0]);
    }

    #[test]
    fn loud_sidetone_is_shown_but_not_on_offer() {
        let mut frame = samples::reply(Query::Audio);
        frame[62] = 10;
        assert_eq!(Setting::Sidetone.read(&frame), Some(10));
        assert_eq!(Setting::Sidetone.values().last(), Some(&5));
        assert_eq!(Setting::Sidetone.position(10), 5);
    }

    #[test]
    fn unusual_minutes_find_the_nearest_step_below() {
        assert_eq!(Setting::AutoOff.position(30), 5);
        assert_eq!(Setting::AutoOff.position(44), 5);
        assert_eq!(Setting::AutoOff.position(0), 0);
        assert_eq!(Setting::MuteLight.position(10), 3);
    }
}
