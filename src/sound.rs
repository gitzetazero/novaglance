//! The sounds: short, soft notes, worked out when needed.

use crate::alerts::Notice;
use crate::protocol::Setting;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Connected,
    Disconnected,
    LowBattery,
    Charging,
    Unplugged,
    Enough,
    Full,
    /// A setting was changed to this position in `Setting::values`.
    Option(Setting, u8),
    Startup(bool),
    Language,
    /// Checking for updates every day was switched on or off.
    Daily(bool),
    Update,
}

impl From<Notice> for Sound {
    fn from(notice: Notice) -> Self {
        match notice {
            Notice::Connected(_) => Sound::Connected,
            Notice::Away(_) => Sound::Disconnected,
            Notice::Low(_) => Sound::LowBattery,
            Notice::Charging(_) => Sound::Charging,
            Notice::Unplugged(_) => Sound::Unplugged,
            Notice::Enough(_) => Sound::Enough,
            Notice::Full => Sound::Full,
            Notice::Sidetone => Sound::Option(Setting::Sidetone, 1),
            Notice::Update(_) | Notice::UpToDate | Notice::NotChecked => Sound::Update,
        }
    }
}

pub const RATE: usize = 22050;
/// Every sound fits in this and has faded out by then.
pub const SAMPLES: usize = RATE;
/// When a note starts, as a sample number, and its pitch in hertz. A pitch of
/// 0 is no note.
type Notes = [(usize, f32); 4];
const NONE: (usize, f32) = (0, 0.0);

const A4: f32 = 440.0;
const D5: f32 = 587.33;
const G5: f32 = 783.99;
const A5: f32 = 880.0;
const D6: f32 = 1174.66;

// SAFETY: plain functions of the C library every system comes with.
unsafe extern "C" {
    safe fn sinf(x: f32) -> f32;
    safe fn cosf(x: f32) -> f32;
    safe fn powf(x: f32, y: f32) -> f32;
}

impl Sound {
    fn notes(self) -> Notes {
        let two = |a, b| [a, b, NONE, NONE];
        let three = |a, b, c| [a, b, c, NONE];
        match self {
            Sound::Connected => two((0, A4), (2_646, D5)),
            Sound::Disconnected => two((0, D5), (2_646, A4)),
            Sound::LowBattery => three((0, G5), (3_308, G5), (6_615, D5)),
            Sound::Charging => three((0, A4), (1_985, D5), (3_969, A5)),
            Sound::Unplugged => two((0, A5), (2_646, D5)),
            Sound::Enough => three((0, D5), (2_646, D5), (5_292, A5)),
            Sound::Full => [(0, D5), (1_985, G5), (3_969, A5), (5_954, D6)],
            Sound::Startup(true) => two((0, D5), (1_544, D6)),
            Sound::Startup(false) => two((0, D6), (1_544, D5)),
            Sound::Language => three((0, 659.0), (1_100, G5), (2_200, 988.0)),
            Sound::Daily(true) => two((0, G5), (1_544, 1318.5)),
            Sound::Daily(false) => two((0, 1318.5), (1_544, G5)),
            // A little fanfare.
            Sound::Update => [(0, G5), (1_764, G5), (3_528, 988.0), (5_292, 1318.5)],
            Sound::Option(setting, position) => option(setting, position.into()),
        }
    }

    pub fn write(self, out: &mut [i16; SAMPLES]) {
        out.fill(0);
        for (start, hertz) in self.notes() {
            if hertz > 0.0 {
                add(&mut out[start..], hertz, 7_000.0, 0.99955);
                // A faint octave above gives the sound of a small bell.
                add(&mut out[start..], hertz * 2.0, 1_400.0, 0.9991);
            }
        }
        // The last 50 ms fade to silence.
        const FADE: usize = RATE / 20;
        for (i, sample) in out.iter_mut().rev().take(FADE).enumerate() {
            *sample = (*sample as i32 * i as i32 / FADE as i32) as i16;
        }
    }
}

/// Every option, and every step of a slider, sounds different.
fn option(setting: Setting, position: usize) -> Notes {
    let last = setting.values().len() - 1;
    // Sliders climb one octave and a half from low to high.
    let step = |base: f32| base * powf(2.0, 1.5 * position as f32 / last as f32);
    let two = |a, b| [a, b, NONE, NONE];
    match (setting, position) {
        // One tone.
        (Setting::Microphone, _) => [(0, step(330.0)), NONE, NONE, NONE],
        // A tone and its echo, as this is your own voice coming back.
        (Setting::Sidetone, _) => two((0, step(294.0)), (2_426, step(294.0))),
        // Tick, tock.
        (Setting::AutoOff, _) => two((0, step(349.0)), (1_764, step(262.0))),
        // One light more, one note more.
        (Setting::MuteLight, 0) => two((0, 659.0), (1_764, 330.0)),
        (Setting::MuteLight, 1) => [(0, 494.0), NONE, NONE, NONE],
        (Setting::MuteLight, 2) => two((0, 494.0), (1_544, 622.0)),
        (Setting::MuteLight, _) => [(0, 494.0), (1_544, 622.0), (3_087, 740.0), NONE],
        // Range: low, slow and wide. Speed: a quick run upwards.
        (Setting::Wireless, 0) => [(0, 392.0), (4_410, 523.0), (8_820, 392.0), NONE],
        (Setting::Wireless, _) => [(0, G5), (1_100, 988.0), (2_200, D6), (3_300, 1568.0)],
        // The lid comes off, or goes on.
        (Setting::Limiter, 0) => two((0, 523.0), (1_323, G5)),
        (Setting::Limiter, _) => two((0, G5), (1_323, 523.0)),
    }
}

fn add(out: &mut [i16], hertz: f32, mut volume: f32, decay: f32) {
    // Fades in over 5 ms, so that notes start without a click.
    const ATTACK: f32 = 110.0;
    // Each sample of a sine wave follows from the two before it.
    let angle = 2.0 * core::f32::consts::PI * hertz / RATE as f32;
    let turn = 2.0 * cosf(angle);
    let (mut before, mut now) = (0.0, sinf(angle));
    for (i, sample) in out.iter_mut().enumerate() {
        *sample += (before * volume * (i as f32 / ATTACK).min(1.0)) as i16;
        (before, now) = (now, turn * now - before);
        volume *= decay;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const MESSAGES: [Sound; 13] = [
        Sound::Connected,
        Sound::Disconnected,
        Sound::LowBattery,
        Sound::Charging,
        Sound::Unplugged,
        Sound::Enough,
        Sound::Full,
        Sound::Startup(true),
        Sound::Startup(false),
        Sound::Language,
        Sound::Daily(true),
        Sound::Daily(false),
        Sound::Update,
    ];

    pub fn all() -> Vec<Sound> {
        let options = Setting::ALL.into_iter().flat_map(|setting| {
            (0..setting.values().len()).map(move |at| Sound::Option(setting, at as u8))
        });
        MESSAGES.into_iter().chain(options).collect()
    }

    fn samples(sound: Sound) -> Vec<i32> {
        let mut out = Box::new([0; SAMPLES]);
        sound.write(&mut out);
        out.iter().map(|&v| v.into()).collect()
    }

    fn hertz(s: &[i32]) -> usize {
        let crossings = s.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        crossings * RATE / s.len()
    }

    #[test]
    fn soft_but_audible_and_ends_in_silence() {
        for sound in all() {
            let s = samples(sound);
            let peak = s.iter().map(|v| v.abs()).max().unwrap();
            assert!((6_000..20_000).contains(&peak), "{sound:?} peak {peak}");
            assert!(s[..5].iter().all(|v| v.abs() < 300));
            assert!(s[SAMPLES - 5..].iter().all(|v| v.abs() < 20));
        }
    }

    #[test]
    fn has_no_clicks() {
        for sound in all() {
            let jump = samples(sound).windows(2).map(|w| (w[1] - w[0]).abs()).max();
            assert!(jump.unwrap() < 11_000, "{sound:?} jump {jump:?}");
        }
    }

    #[test]
    fn connecting_rises_and_disconnecting_falls() {
        let first = |sound| hertz(&samples(sound)[..2_646]);
        assert!((420..460).contains(&first(Sound::Connected)));
        assert!((570..605).contains(&first(Sound::Disconnected)));
        assert!((765..805).contains(&first(Sound::LowBattery)));
    }

    #[test]
    fn every_sound_is_different() {
        let all: Vec<_> = all().into_iter().map(|s| (s, samples(s))).collect();
        for (i, (a, first)) in all.iter().enumerate() {
            for (b, second) in &all[i + 1..] {
                assert_ne!(first, second, "{a:?} and {b:?}");
            }
        }
    }
}
