//! Short, soft sounds, worked out when needed.
//!
//! Windows keeps its audio system in a program for good once it has made a
//! sound. So a second copy of the program plays each one and then ends.

use core::mem::{transmute, zeroed};
use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, FreeLibrary, HMODULE};
use windows_sys::Win32::Media::Audio::{
    HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WAVEOUTCAPSW,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Memory::{GetProcessHeap, HEAP_ZERO_MEMORY, HeapAlloc, HeapFree};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, PROCESS_INFORMATION, STARTF_FORCEOFFFEEDBACK, STARTUPINFOW, Sleep,
};
use windows_sys::{s, w};

use crate::protocol::Setting;
use crate::view::Text;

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
}

const RATE: usize = 22050;
/// Every sound fits in this and has faded out by then.
const SAMPLES: usize = RATE;
/// How long the copy stays, until the last output is done.
const FINISHED_MS: u32 = 1_500;

/// When a note starts, as a sample number, and its pitch in hertz. A pitch of
/// 0 is no note.
type Notes = [(usize, f32); 4];
const NONE: (usize, f32) = (0, 0.0);

const A4: f32 = 440.0;
const D5: f32 = 587.33;
const G5: f32 = 783.99;
const A5: f32 = 880.0;
const D6: f32 = 1174.66;

// SAFETY: plain functions of the C library that comes with Windows.
unsafe extern "C" {
    safe fn sinf(x: f32) -> f32;
    safe fn cosf(x: f32) -> f32;
    safe fn powf(x: f32, y: f32) -> f32;
}

impl Sound {
    /// For handing a sound to the copy that plays it.
    fn code(self) -> u16 {
        match self {
            Sound::Option(setting, position) => 16 + ((setting as u16) << 8) + position as u16,
            Sound::Startup(on) => 8 + on as u16,
            Sound::Language => 7,
            Sound::Full => 6,
            Sound::Enough => 5,
            Sound::Unplugged => 4,
            Sound::Charging => 3,
            Sound::LowBattery => 2,
            Sound::Disconnected => 1,
            Sound::Connected => 0,
        }
    }

    fn from_code(code: u16) -> Option<Self> {
        Some(match code {
            0 => Sound::Connected,
            1 => Sound::Disconnected,
            2 => Sound::LowBattery,
            3 => Sound::Charging,
            4 => Sound::Unplugged,
            5 => Sound::Enough,
            6 => Sound::Full,
            7 => Sound::Language,
            8 | 9 => Sound::Startup(code == 9),
            _ => {
                let code = code.checked_sub(16)?;
                let setting = *Setting::ALL.iter().find(|&&s| s as u16 == code >> 8)?;
                let position = (code & 255) as u8;
                setting.values().get(position as usize)?;
                Sound::Option(setting, position)
            }
        })
    }

    /// Starts a copy of this program that plays the sound.
    pub fn play(self) {
        let mut program = [0u16; 1024];
        let command = Text::new("NovaGlance --sound ").number(self.code());
        let mut line = [0u16; 64];
        command.copy_to(&mut line);
        // SAFETY: both texts end in a zero, and both handles are closed.
        unsafe {
            GetModuleFileNameW(null_mut(), program.as_mut_ptr(), program.len() as u32 - 1);
            let mut start: STARTUPINFOW = zeroed();
            start.cb = size_of::<STARTUPINFOW>() as u32;
            // No waiting cursor.
            start.dwFlags = STARTF_FORCEOFFFEEDBACK;
            let mut started: PROCESS_INFORMATION = zeroed();
            let made = CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                0,
                null(),
                null(),
                &start,
                &mut started,
            );
            if made != 0 {
                CloseHandle(started.hThread);
                CloseHandle(started.hProcess);
            }
        }
    }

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
            Sound::Option(setting, position) => option(setting, position.into()),
        }
    }

    fn write(self, out: &mut [i16; SAMPLES]) {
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

/// The few functions used from Windows' sound library. It is loaded only
/// when there is something to play.
struct Library {
    module: HMODULE,
    count: unsafe extern "system" fn() -> u32,
    describe: unsafe extern "system" fn(usize, *mut WAVEOUTCAPSW, u32) -> u32,
    open: unsafe extern "system" fn(
        *mut HWAVEOUT,
        u32,
        *const WAVEFORMATEX,
        usize,
        usize,
        u32,
    ) -> u32,
    prepare: unsafe extern "system" fn(HWAVEOUT, *mut WAVEHDR, u32) -> u32,
    write: unsafe extern "system" fn(HWAVEOUT, *mut WAVEHDR, u32) -> u32,
    reset: unsafe extern "system" fn(HWAVEOUT) -> u32,
    unprepare: unsafe extern "system" fn(HWAVEOUT, *mut WAVEHDR, u32) -> u32,
    close: unsafe extern "system" fn(HWAVEOUT) -> u32,
}

impl Library {
    // The struct already spells out every signature.
    #[allow(clippy::missing_transmute_annotations)]
    fn load() -> Option<Self> {
        // SAFETY: each signature is the documented one for its name.
        unsafe {
            let module = LoadLibraryExW(w!("winmm.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            Some(Library {
                module,
                count: transmute(GetProcAddress(module, s!("waveOutGetNumDevs"))?),
                describe: transmute(GetProcAddress(module, s!("waveOutGetDevCapsW"))?),
                open: transmute(GetProcAddress(module, s!("waveOutOpen"))?),
                prepare: transmute(GetProcAddress(module, s!("waveOutPrepareHeader"))?),
                write: transmute(GetProcAddress(module, s!("waveOutWrite"))?),
                reset: transmute(GetProcAddress(module, s!("waveOutReset"))?),
                unprepare: transmute(GetProcAddress(module, s!("waveOutUnprepareHeader"))?),
                close: transmute(GetProcAddress(module, s!("waveOutClose"))?),
            })
        }
    }

    fn is_headset(&self, device: u32) -> bool {
        // SAFETY: `caps` is local and its size is passed along.
        unsafe {
            let mut caps: WAVEOUTCAPSW = zeroed();
            (self.describe)(device as usize, &mut caps, size_of::<WAVEOUTCAPSW>() as u32);
            let name = caps.szPname;
            names_headset(&name)
        }
    }
}

fn names_headset(name: &[u16]) -> bool {
    name.windows(11)
        .any(|part| "SteelSeries".encode_utf16().eq(part.iter().copied()))
}

const MAX_OUTPUTS: usize = 4;

/// Windows reads this while playing, so it stays put on the heap.
struct Playing {
    samples: [i16; SAMPLES],
    outputs: [(HWAVEOUT, WAVEHDR); MAX_OUTPUTS],
    count: usize,
}

/// A playing sound. Dropping it stops the sound and frees everything.
/// What the copy does: plays the sound with this code and waits for its end.
pub fn play_code(code: u16) {
    let playing = Sound::from_code(code).and_then(Chime::play);
    if playing.is_some() {
        // SAFETY: no pointers involved.
        unsafe { Sleep(FINISHED_MS) };
    }
}

struct Chime {
    library: Library,
    playing: *mut Playing,
}

impl Chime {
    fn play(sound: Sound) -> Option<Self> {
        let library = Library::load()?;
        // SAFETY: all zeros is a valid `Playing`. It is freed in `drop`,
        // after playback has stopped.
        let chime = unsafe {
            let playing = HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size_of::<Playing>());
            if playing.is_null() {
                FreeLibrary(library.module);
                return None;
            }
            let playing: *mut Playing = playing.cast();
            sound.write(&mut (*playing).samples);
            Chime { library, playing }
        };
        if sound == Sound::Disconnected {
            // The dongle remains an output while the headset is off. Sound
            // sent there would be lost, so all the others are used.
            // SAFETY: no pointers involved.
            for device in 0..unsafe { (chime.library.count)() } {
                if !chime.library.is_headset(device) {
                    chime.start(device);
                }
            }
        } else {
            chime.start(WAVE_MAPPER);
        }
        Some(chime)
    }

    fn start(&self, device: u32) {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        const HEADER: u32 = size_of::<WAVEHDR>() as u32;
        // SAFETY: `playing` is valid until `drop`, and this thread is the
        // only one that changes it.
        unsafe {
            let playing = &mut *self.playing;
            let Some((handle, header)) = playing.outputs.get_mut(playing.count) else {
                return;
            };
            if (self.library.open)(handle, device, &format, 0, 0, 0) != 0 {
                return;
            }
            playing.count += 1;
            header.lpData = playing.samples.as_mut_ptr().cast();
            header.dwBufferLength = SAMPLES as u32 * 2;
            (self.library.prepare)(*handle, header, HEADER);
            (self.library.write)(*handle, header, HEADER);
        }
    }
}

impl Drop for Chime {
    fn drop(&mut self) {
        // SAFETY: playback is stopped before its data and code go away.
        unsafe {
            let playing = &mut *self.playing;
            for (handle, header) in &mut playing.outputs[..playing.count] {
                (self.library.reset)(*handle);
                (self.library.unprepare)(*handle, header, size_of::<WAVEHDR>() as u32);
                (self.library.close)(*handle);
            }
            HeapFree(GetProcessHeap(), 0, self.playing.cast());
            FreeLibrary(self.library.module);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MESSAGES: [Sound; 10] = [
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
    ];

    fn all() -> Vec<Sound> {
        let options = Setting::ALL.into_iter().flat_map(|setting| {
            (0..setting.values().len()).map(move |at| Sound::Option(setting, at as u8))
        });
        MESSAGES.into_iter().chain(options).collect()
    }

    #[test]
    fn the_playing_copy_gets_the_same_sound() {
        let all = all();
        for sound in &all {
            assert_eq!(Sound::from_code(sound.code()), Some(*sound));
        }
        let known = (0..=u16::MAX).filter_map(Sound::from_code).count();
        assert_eq!(known, all.len());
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

    #[test]
    fn the_headset_is_recognised_in_a_cut_off_name() {
        let name = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert!(names_headset(&name("Altavoces (SteelSeries Arctis N")));
        assert!(!names_headset(&name("Altavoces (Realtek Audio)")));
        assert!(!names_headset(&[]));
    }

    #[test]
    #[ignore = "plays every sound aloud"]
    fn plays_on_this_pc() {
        let buttons = [Setting::Wireless, Setting::Limiter, Setting::MuteLight];
        let options = buttons.into_iter().flat_map(|setting| {
            (0..setting.values().len()).map(move |at| Sound::Option(setting, at as u8))
        });
        for sound in MESSAGES.into_iter().chain(options) {
            let chime = Chime::play(sound).unwrap();
            // SAFETY: `chime` is alive, so its data is too.
            let count = unsafe { (*chime.playing).count };
            println!("{sound:?}: {count} output(s)");
            std::thread::sleep(std::time::Duration::from_millis(FINISHED_MS.into()));
            // SAFETY: as above.
            let done = unsafe {
                (&(*chime.playing).outputs)[..count]
                    .iter()
                    .all(|o| o.1.dwFlags & 1 == 1)
            };
            assert!(done, "{sound:?} did not finish");
            assert!(count > 0 || sound == Sound::Disconnected);
        }
    }
}
