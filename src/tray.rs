//! The icon next to the clock.

use core::ptr::null_mut;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO, SM_CXSMICON, WM_APP,
};

use crate::alerts::LOW;
use crate::canvas::{Rect, mix};
use crate::digits;
use crate::logo::Logo;
use crate::paint::{self, Align, Picture, font};
use crate::protocol::{Power, Radio};
use crate::session::Link;
use crate::view::{self, Text};

pub const MESSAGE: u32 = WM_APP;

fn data(owner: HWND) -> NOTIFYICONDATAW {
    // SAFETY: plain data; zero means "not set".
    let mut data: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = owner;
    data.uID = 1;
    data
}

/// Shows the current state. There is an icon only while the headset is
/// connected.
pub fn update(owner: HWND, link: Link) {
    if !matches!(link, Link::Dongle(Radio::Connected { .. })) {
        remove(owner);
        return;
    }
    let mut data = data(owner);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
    data.uCallbackMessage = MESSAGE;
    // SAFETY: no pointers involved.
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
    data.hIcon = icon(link, size);
    view::tooltip(link).copy_to(&mut data.szTip);
    // SAFETY: `data` is filled in and Windows copies the icon.
    unsafe {
        if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 && Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
        DestroyIcon(data.hIcon);
    }
}

pub fn remove(owner: HWND) {
    // SAFETY: only the owner and id are read.
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data(owner));
    }
}

/// Below this size the number is drawn by hand; font text would blur.
const FONT_FROM: i32 = 20;

fn icon(link: Link, size: i32) -> HICON {
    let side = size as f32;
    let light = paint::taskbar_is_light();
    let pick = |on_light: u32, on_dark: u32| if light { on_light } else { on_dark };
    let ink = pick(0x1A1A1A, 0xFFFFFF);
    let Link::Dongle(Radio::Connected { battery, power }) = link else {
        return null_mut();
    };
    // Red when low and green while charging; plain otherwise.
    let (number, charge) = match power {
        Power::Charging | Power::PluggedIn => {
            let green = pick(0x1B7F2A, 0x6EE36E);
            (green, green)
        }
        _ if battery <= LOW => {
            let red = pick(0xBA1A1A, 0xFF6B60);
            (red, red)
        }
        _ => (ink, pick(0x006A66, 0x4FD8D0)),
    };
    let by_hand = size < FONT_FROM;
    let logo = Logo {
        size: side,
        battery: Some(battery as f32),
        cups: if by_hand { 32.0 / side } else { 6.0 },
        frame: ink,
        charge,
        empty: ink,
    };

    let Some(mut picture) = Picture::new(size, size, 1.0) else {
        return null_mut();
    };
    // Font text is drawn white on black first: its brightness is its opacity.
    if !by_hand {
        let text = Text::new("").number(battery.into());
        let height = if battery < 100 { 0.58 } else { 0.42 };
        let place = Rect::new(0.0, side * 0.36, side, side * 0.6);
        let font = font(side * height, 600);
        picture.text(text.units(), place, font, Align::Center, 0xFFFFFF, false);
    }
    let canvas = picture.canvas();
    let digits_top = canvas.width - digits::HEIGHT - 1;
    for (i, pixel) in canvas.pixels.iter_mut().enumerate() {
        let (x, y) = (i % canvas.width, i / canvas.width);
        let (mut color, mut alpha) = logo.pixel(x, y);
        let text = if by_hand {
            (y >= digits_top && digits::covers(battery, x, y - digits_top)) as u8 as f32
        } else {
            (*pixel & 255) as f32 / 255.0
        };
        if text > alpha {
            (color, alpha) = (number, text);
        }
        // Windows wants colours multiplied by their opacity.
        *pixel = ((alpha * 255.0) as u32) << 24 | mix(0, color, alpha);
    }
    // SAFETY: Windows copies both bitmaps into the icon.
    unsafe {
        let mask = CreateBitmap(size, size, 1, 1, core::ptr::null());
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: picture.bitmap,
        });
        DeleteObject(mask);
        icon
    }
}
