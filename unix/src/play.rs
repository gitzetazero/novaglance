//! Plays the sounds with a player that the system already has, so nothing of
//! it stays in memory.

use std::process::{Command, Stdio};

use crate::files;
use crate::sound::{RATE, SAMPLES, Sound};

/// The first one that works is used.
#[cfg(target_os = "macos")]
const PLAYERS: &[&[&str]] = &[&["/usr/bin/afplay"]];
#[cfg(not(target_os = "macos"))]
const PLAYERS: &[&[&str]] = &[&["pw-play"], &["paplay"], &["aplay", "-q"]];

pub fn play(sound: Sound) {
    std::thread::spawn(move || {
        let mut samples = Box::new([0; SAMPLES]);
        sound.write(&mut samples);
        let Ok(file) = files::write("sound.wav", &wav(&samples[..])) else {
            return;
        };
        for player in PLAYERS {
            let done = Command::new(player[0])
                .args(&player[1..])
                .arg(&file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if done.is_ok_and(|status| status.success()) {
                return;
            }
        }
    });
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let rate = RATE as u32;
    let mut out = Vec::with_capacity(44 + size as usize);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    // Plain samples, one channel.
    out.extend([1, 0, 1, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    // Two bytes and 16 bits per sample.
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_sound_file() {
        let file = wav(&[1, -1]);
        assert_eq!(file.len(), 48);
        assert_eq!(file[4..8], 40u32.to_le_bytes());
        assert_eq!(file[40..], [4, 0, 0, 0, 1, 0, 255, 255]);
    }
}
