//! The tray icon, as pixels.

use crate::alerts::LOW;
use crate::digits;
use crate::logo::{self, Logo};
use crate::protocol::{Power, Radio};
use crate::session::Link;

/// Width and height of the smallest icon with a number in it.
pub const SIDE: usize = 22;

/// One pixel: red, green, blue and opacity.
type Pixel = [u8; 4];

fn paint(logo: Logo, over: impl Fn(usize, usize) -> Option<u32>) -> Vec<Pixel> {
    let side = logo.size as usize;
    let pixel = |at| {
        let (x, y) = (at % side, at / side);
        let (color, alpha) = match over(x, y) {
            Some(color) => (color, 1.0),
            None => logo.pixel(x, y),
        };
        let [_, r, g, b] = color.to_be_bytes();
        [r, g, b, (alpha * 255.0) as u8]
    };
    (0..side * side).map(pixel).collect()
}

/// The headset with the battery level as a number inside. Drawn `scale` times
/// as large as `SIDE`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn numbered(link: Link, light: bool, scale: usize) -> Vec<Pixel> {
    let pick = |on_light, on_dark| if light { on_light } else { on_dark };
    let ink = pick(0x1A1A1A, 0xFFFFFF);
    let (battery, power) = match link {
        Link::Dongle(Radio::Connected { battery, power }) => (battery, power),
        _ => (0, Power::Unknown),
    };
    // Red when low and green while charging; plain otherwise.
    let (number, charge) = match power {
        Power::Charging | Power::PluggedIn => [pick(0x1B7F2A, 0x6EE36E); 2].into(),
        _ if battery <= LOW => [pick(0xBA1A1A, 0xFF6B60); 2].into(),
        _ => (ink, pick(0x006A66, 0x4FD8D0)),
    };
    let logo = Logo {
        size: (SIDE * scale) as f32,
        battery: Some(battery.into()),
        // Two pixels.
        cups: 64.0 / SIDE as f32,
        frame: ink,
        charge,
        empty: ink,
    };
    const LEFT: usize = (SIDE - 16) / 2;
    const TOP: usize = SIDE - digits::HEIGHT - 2;
    paint(logo, |x, y| {
        let x = (x / scale).checked_sub(LEFT)?;
        let y = (y / scale).checked_sub(TOP)?;
        digits::covers(battery, x, y).then_some(number)
    })
}

/// The plain logo in one colour, with the ear cups as the gauge.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn plain(battery: u8, color: u32, side: usize) -> Vec<Pixel> {
    let logo = Logo {
        size: side as f32,
        battery: Some(battery.into()),
        cups: logo::WIDE,
        frame: color,
        charge: color,
        empty: color,
    };
    paint(logo, |_, _| None)
}
