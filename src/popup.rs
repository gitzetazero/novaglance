//! A short message above everything else, including borderless games.
//!
//! It is an ordinary window: it never takes the focus, lets clicks through,
//! and does not look into, hook or draw inside any other program.

use core::mem::zeroed;
use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::APP;
use crate::alerts::Notice;
use crate::anim::Motion;
use crate::canvas::Rect;
use crate::lang;
use crate::logo::{self, Logo};
use crate::paint::{self, Align, Picture, Scheme, font};
use crate::view;
use crate::window;

pub const CLASS: *const u16 = w!("NovaGlance.Popup");
const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 80.0;
const MARGIN: f32 = 24.0;
const SHOWN_MS: u32 = 7_000;
const TIMER_HIDE: usize = 1;
const TIMER_FRAME: usize = 2;

/// What the popup shows, and what is moving.
#[derive(Clone, Copy)]
pub struct State {
    notice: Notice,
    /// 0 hidden, 1 fully there.
    fade: Motion,
    level: Motion,
    closing: bool,
    animated: bool,
    /// Resting place on the screen.
    left: i32,
    top: i32,
}

impl State {
    pub const fn new() -> Self {
        State {
            notice: Notice::Full,
            fade: Motion::still(0.0),
            level: Motion::still(0.0),
            closing: false,
            animated: false,
            left: 0,
            top: 0,
        }
    }
}

pub fn show(notice: Notice) {
    close();
    let now = paint::now();
    let mut state = State::new();
    state.notice = notice;
    state.animated = paint::animations_wanted();
    let (from, to) = match notice {
        Notice::Away(_)
        | Notice::Sidetone
        | Notice::Update(_)
        | Notice::UpToDate
        | Notice::NotChecked => (0.0, 0.0),
        // Draining down to what is left; filling up for the others.
        Notice::Low(battery) => (100.0, battery as f32),
        Notice::Connected(battery) | Notice::Charging(battery) | Notice::Enough(battery) => {
            (0.0, battery as f32)
        }
        Notice::Unplugged(battery) => (battery as f32, battery as f32),
        Notice::Full => (0.0, 100.0),
    };
    state.level = Motion::still(from);
    state
        .fade
        .aim(1.0, now, if state.animated { 220 } else { 0 });
    state
        .level
        .aim(to, now, if state.animated { 1_100 } else { 0 });
    // SAFETY: the class was registered at start; all structs are local.
    unsafe {
        // The screen the user is looking at.
        let screen = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(screen, &mut monitor);
        let area = monitor.rcMonitor;
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            CLASS,
            w!("NovaGlance"),
            WS_POPUP,
            area.left,
            area.top,
            10,
            10,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return;
        }
        APP.popup.set(window);
        // Read out by screen readers.
        let headline = view::notice(notice).0;
        SetWindowTextW(window, headline.units().as_ptr());
        let corners = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corners).cast(),
            4,
        );
        let scale = GetDpiForWindow(window) as f32 / 96.0;
        let width = (WIDTH * scale) as i32;
        let margin = (MARGIN * scale) as i32;
        state.left = area.right - width - margin;
        state.top = area.top + margin;
        APP.popup_state.set(state);
        place(window, &state, now);
        SetWindowPos(
            window,
            HWND_TOPMOST,
            0,
            0,
            width,
            (HEIGHT * scale) as i32,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_SHOWWINDOW,
        );
        SetTimer(window, TIMER_HIDE, SHOWN_MS, None);
        SetTimer(window, TIMER_FRAME, USER_TIMER_MINIMUM, None);
    }
}

pub fn close() {
    let window = APP.popup.get();
    if !window.is_null() {
        // SAFETY: the handle is cleared when the window is destroyed.
        unsafe {
            DestroyWindow(window);
        }
    }
}

fn leave(window: HWND) {
    let mut state = APP.popup_state.get();
    state.closing = true;
    let ms = if state.animated { 180 } else { 0 };
    state.fade.aim(0.0, paint::now(), ms);
    APP.popup_state.set(state);
    // SAFETY: no pointers involved.
    unsafe {
        KillTimer(window, TIMER_HIDE);
        SetTimer(window, TIMER_FRAME, USER_TIMER_MINIMUM, None);
    }
}

/// Slides down a little while fading in, and back up while fading out.
fn place(window: HWND, state: &State, now: u64) {
    let fade = state.fade.at(now);
    // SAFETY: no pointers involved.
    unsafe {
        let slide = (1.0 - fade) * 20.0 * GetDpiForWindow(window) as f32 / 96.0;
        SetLayeredWindowAttributes(window, 0, (fade * 255.0) as u8, LWA_ALPHA);
        SetWindowPos(
            window,
            null_mut(),
            state.left,
            state.top - slide as i32,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

fn frame(window: HWND) {
    let (state, now) = (APP.popup_state.get(), paint::now());
    if state.closing && !state.fade.moving(now) {
        close();
        return;
    }
    place(window, &state, now);
    paint::repaint(window);
    if !state.fade.moving(now) && !state.level.moving(now) {
        // SAFETY: no pointers involved.
        unsafe {
            KillTimer(window, TIMER_FRAME);
        }
    }
}

pub unsafe extern "system" fn procedure(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => draw(window),
        WM_TIMER if w == TIMER_HIDE => leave(window),
        WM_TIMER => frame(window),
        WM_DESTROY => {
            APP.popup.set(null_mut());
            crate::release_memory();
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, msg, w, l) },
    }
    0
}

fn draw(window: HWND) {
    // SAFETY: BeginPaint and EndPaint are paired; structs are local.
    unsafe {
        let mut ps = zeroed();
        let dc = BeginPaint(window, &mut ps);
        let mut r: RECT = zeroed();
        GetClientRect(window, &mut r);
        let scale = GetDpiForWindow(window) as f32 / 96.0;
        if r.right > 0
            && r.bottom > 0
            && let Some(mut picture) = Picture::new(r.right, r.bottom, scale)
        {
            let state = APP.popup_state.get();
            let level = state.level.at(paint::now());
            draw_notice(&mut picture, paint::scheme(), state.notice, level);
            picture.show(dc);
        }
        EndPaint(window, &ps);
    }
}

fn draw_notice(p: &mut Picture, c: &Scheme, notice: Notice, level: f32) {
    p.mirrored = lang::now().rtl;
    let (headline, detail) = view::notice(notice);
    let (card, ink, charge) = match notice {
        Notice::Low(_) | Notice::Sidetone => (c.error_container, c.on_error_container, c.error),
        Notice::Away(_) | Notice::NotChecked => (c.container, c.on_surface, c.primary),
        _ => (c.primary_container, c.on_primary_container, c.primary),
    };
    p.canvas().clear(card);
    if let Notice::Connected(_) = notice {
        p.photo(Rect::new(12.0, 8.0, 60.0, 64.0), &window::HEADSET, 1.0);
    } else {
        let logo = Logo {
            size: 44.0,
            battery: (!matches!(notice, Notice::Away(_) | Notice::Sidetone) && !notice.is_update())
                .then_some(level),
            cups: logo::WIDE,
            frame: ink,
            charge,
            empty: ink,
        };
        p.logo(20.0, 18.0, logo);
    }
    let line = Rect::new(84.0, 16.0, 282.0, 24.0);
    let size = font(16.0, 600);
    p.text(headline.units(), line, size, Align::Left, ink, false);
    let line = Rect::new(84.0, 40.0, 282.0, 22.0);
    let size = font(13.0, 400);
    p.text(detail.units(), line, size, Align::Left, ink, false);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::session::Link;
    use crate::update::Version;

    /// Every popup below each other, in the language in use.
    pub fn picture(c: &Scheme) -> Vec<Picture> {
        [
            Notice::Connected(72),
            Notice::Away(Link::Dongle(crate::protocol::Radio::HeadsetOff)),
            Notice::Away(Link::Dongle(crate::protocol::Radio::NotPaired)),
            Notice::Away(Link::NoDongle),
            Notice::Away(Link::NoAnswer),
            Notice::Low(20),
            Notice::Charging(41),
            Notice::Unplugged(64),
            Notice::Enough(80),
            Notice::Full,
            Notice::Sidetone,
            Notice::Update(Version(0x0A0A0A)),
            Notice::UpToDate,
            Notice::NotChecked,
        ]
        .into_iter()
        .map(|notice| {
            let mut p = Picture::new(WIDTH as i32, HEIGHT as i32, 1.0).unwrap();
            draw_notice(&mut p, c, notice, 60.0);
            p
        })
        .collect()
    }
}
