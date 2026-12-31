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
use crate::sound::{RATE, SAMPLES, Sound};
use crate::view::Text;

/// How long the copy stays, until the last output is done.
const FINISHED_MS: u32 = 1_500;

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
    use crate::sound::tests::{MESSAGES, all};

    #[test]
    fn the_playing_copy_gets_the_same_sound() {
        let all = all();
        for sound in &all {
            assert_eq!(Sound::from_code(sound.code()), Some(*sound));
        }
        let known = (0..=u16::MAX).filter_map(Sound::from_code).count();
        assert_eq!(known, all.len());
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
