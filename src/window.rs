//! The details panel above the tray. It exists only while it is open and
//! closes when something else is clicked.

use core::mem::zeroed;
use core::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::APP;
use crate::alerts::LOW;
use crate::anim::Motion;
use crate::canvas::{Rect, mix};
use crate::lang;
use crate::logo::{self, Logo};
use crate::paint::{self, Align, Font, Photo, Picture, Scheme, font};
use crate::protocol::{Power, Radio, Setting};
use crate::session::{Link, Session};
use crate::startup;
use crate::update::Update;
use crate::view::{self, Text};

/// Something that reacts to the pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Nothing,
    Refresh,
    Quit,
    /// Opens the options, or goes back from them.
    Options,
    Startup,
    Daily,
    Update,
    /// 0 for the same as Windows, otherwise one more than in `lang::ALL`.
    Language(usize),
    /// A position in `Setting::values`.
    Value(Setting, usize),
}

pub const CLASS: *const u16 = w!("NovaGlance.Details");

// Layout, in pixels at 100% scaling.
const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 680.0;
const HEIGHT_AWAY: f32 = 252.0;
const HEIGHT_OPTIONS: f32 = 700.0;
/// Shown while there is no tray icon, and so no menu to quit from.
const QUIT: Rect = Rect::new(248.0, 202.0, 136.0, 36.0);
const OPTIONS: Rect = Rect::new(302.0, 10.0, 40.0, 40.0);
const BACK: Rect = Rect::new(12.0, 10.0, 40.0, 40.0);
const REFRESH: Rect = Rect::new(344.0, 10.0, 40.0, 40.0);
/// The track of the sliders, and how far it runs.
const TRACK_LEFT: f32 = 38.0;
const TRACK_WIDTH: f32 = 324.0;
/// Where the switches end.
const RIGHT: f32 = 368.0;
/// The rows above the languages, in the order of the keyboard.
const ROWS: [(Target, Rect); 3] = [
    (Target::Startup, Rect::new(16.0, 60.0, 368.0, 44.0)),
    (Target::Daily, Rect::new(16.0, 108.0, 368.0, 44.0)),
    (Target::Update, Rect::new(16.0, 156.0, 368.0, 44.0)),
];
const LANGUAGES: Rect = Rect::new(16.0, 208.0, 368.0, 476.0);
const COLUMNS: usize = 3;

pub static HEADSET: Photo = Photo::new(include_bytes!(concat!(
    env!("OUT_DIR"),
    "/headset-small.bin"
)));

/// Top edge and height of a setting's row.
const fn row(setting: Setting) -> (f32, f32) {
    match setting {
        Setting::Microphone => (214.0, 54.0),
        Setting::Sidetone => (268.0, 54.0),
        Setting::AutoOff => (322.0, 54.0),
        Setting::MuteLight => (380.0, 66.0),
        Setting::Wireless => (446.0, 86.0),
        Setting::Limiter => (534.0, 48.0),
    }
}

const fn is_slider(setting: Setting) -> bool {
    matches!(
        setting,
        Setting::Microphone | Setting::Sidetone | Setting::AutoOff
    )
}

/// One button of a row of buttons, at the bottom of the setting's row.
fn button(setting: Setting, position: usize) -> Rect {
    let width = 332.0 / setting.values().len() as f32;
    let (top, height) = row(setting);
    let left = 34.0 + position as f32 * width;
    Rect::new(left, top + height - 38.0, width, 32.0)
}

/// One entry of the list of languages, counted as in `Target::Language`.
fn language(choice: usize) -> Rect {
    let Some(index) = choice.checked_sub(1) else {
        // The same as Windows: next to the heading.
        return Rect::new(194.0, 213.0, 182.0, 28.0);
    };
    let (column, line) = (index % COLUMNS, index / COLUMNS);
    let left = 24.0 + column as f32 * 118.0;
    Rect::new(left, 244.0 + line as f32 * 31.0, 116.0, 28.0)
}

fn height(session: &Session) -> f32 {
    if APP.options_open.get() {
        HEIGHT_OPTIONS
    } else if session.connected() {
        HEIGHT
    } else {
        HEIGHT_AWAY
    }
}

const TIMER_FRAME: usize = 1;

/// Everything on the panel that can move.
#[derive(Clone, Copy)]
pub struct Panel {
    /// 0 hidden, 1 fully there.
    fade: Motion,
    height: Motion,
    level: Motion,
    /// Position of each setting, in steps.
    settings: [Motion; Setting::COUNT],
    hover: Motion,
    /// What `hover` applies to; kept while it fades out.
    hovered: Target,
    /// Top edge of the highlighted row.
    focus: Motion,
    /// Turn of the refresh icon, in degrees.
    turn: Motion,
    /// 0 the headset, 1 the options.
    page: Motion,
    startup: Motion,
    daily: Motion,
    closing: bool,
    animated: bool,
    /// Resting place of the bottom left corner on the screen.
    left: i32,
    bottom: i32,
}

impl Panel {
    pub const fn new() -> Self {
        const STILL: Motion = Motion::still(0.0);
        Panel {
            fade: STILL,
            height: STILL,
            level: STILL,
            settings: [STILL; Setting::COUNT],
            hover: STILL,
            hovered: Target::Nothing,
            focus: STILL,
            turn: STILL,
            page: STILL,
            startup: STILL,
            daily: STILL,
            closing: false,
            animated: false,
            left: 0,
            bottom: 0,
        }
    }

    fn moving(&self, now: u64) -> bool {
        [
            self.fade,
            self.height,
            self.level,
            self.hover,
            self.focus,
            self.turn,
            self.page,
            self.startup,
            self.daily,
        ]
        .iter()
        .chain(&self.settings)
        .any(|motion| motion.moving(now))
    }

    /// Sends everything to where it belongs now.
    fn aim(&mut self, now: u64) {
        let session = APP.session.get();
        let ms = |ms| if self.animated { ms } else { 0 };
        let (quick, normal, slow) = (ms(120), ms(220), ms(700));

        self.fade
            .aim(if self.closing { 0.0 } else { 1.0 }, now, normal);
        let height = height(&session);
        if self.height.at(now) == 0.0 {
            self.height = Motion::still(height);
        }
        self.height.aim(height, now, normal);
        self.level
            .aim(battery(&session).unwrap_or(0) as f32, now, slow);
        for (setting, motion) in Setting::ALL.into_iter().zip(&mut self.settings) {
            match APP.drag.get() {
                Some((dragged, position)) if dragged == setting => {
                    motion.aim(position as f32, now, quick);
                }
                _ => {
                    let value = session.value(setting).unwrap_or(0);
                    motion.aim(setting.position(value) as f32, now, normal);
                }
            }
        }
        let page = APP.options_open.get() as u8 as f32;
        self.page.aim(page, now, normal);
        let startup = APP.startup.get() as u8 as f32;
        self.startup.aim(startup, now, normal);
        let daily = APP.daily.get() as u8 as f32;
        self.daily.aim(daily, now, normal);
        let target = APP.hover.get();
        if target == Target::Nothing {
            self.hover.aim(0.0, now, normal);
        } else {
            if target != self.hovered {
                self.hover = Motion::still(0.0);
                self.hovered = target;
            }
            self.hover.aim(1.0, now, quick);
        }
        if let Some(setting) = APP.focus.get() {
            let top = row(setting).0;
            if self.focus.at(now) == 0.0 {
                self.focus = Motion::still(top);
            }
            self.focus.aim(top, now, quick);
        }
    }

    /// How strongly `target` is lit up by the pointer.
    fn glow(&self, target: Target, now: u64) -> f32 {
        if self.hovered == target {
            self.hover.at(now)
        } else {
            0.0
        }
    }
}

fn battery(session: &Session) -> Option<u8> {
    match session.link {
        Link::Dongle(Radio::Connected { battery, .. }) => Some(battery),
        _ => None,
    }
}

/// Starts whatever has to move, and repaints.
pub fn sync(window: HWND) {
    let now = paint::now();
    let mut panel = APP.panel.get();
    panel.aim(now);
    APP.panel.set(panel);
    // SAFETY: no pointers involved.
    unsafe {
        SetTimer(window, TIMER_FRAME, USER_TIMER_MINIMUM, None);
    }
    paint::repaint(window);
}

/// One step of the animations. The timer runs only while something moves.
fn frame(window: HWND) {
    let (panel, now) = (APP.panel.get(), paint::now());
    if panel.closing && !panel.fade.moving(now) {
        destroy();
        return;
    }
    place(window, &panel, now);
    paint::repaint(window);
    if !panel.moving(now) {
        // SAFETY: no pointers involved.
        unsafe {
            KillTimer(window, TIMER_FRAME);
        }
    }
}

/// Slides up a little while fading in, and back down while fading out.
fn place(window: HWND, panel: &Panel, now: u64) {
    let fade = panel.fade.at(now);
    // SAFETY: no pointers involved.
    unsafe {
        let scale = GetDpiForWindow(window) as f32 / 96.0;
        let height = (panel.height.at(now) * scale) as i32;
        let slide = ((1.0 - fade) * 24.0 * scale) as i32;
        SetLayeredWindowAttributes(window, 0, (fade * 255.0) as u8, LWA_ALPHA);
        SetWindowPos(
            window,
            core::ptr::null_mut(),
            panel.left,
            panel.bottom - height + slide,
            (WIDTH * scale) as i32,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn is_open() -> bool {
    !APP.window.get().is_null() && !APP.panel.get().closing
}

pub fn open() {
    let existing = APP.window.get();
    if !existing.is_null() {
        // It may be on its way out; bring it back.
        let mut panel = APP.panel.get();
        panel.closing = false;
        APP.panel.set(panel);
        sync(existing);
        // SAFETY: the handle is cleared when the window is destroyed.
        unsafe {
            SetForegroundWindow(existing);
        }
        return;
    }
    // SAFETY: the class was registered at start; all structs are local.
    unsafe {
        let mut pointer: POINT = zeroed();
        GetCursorPos(&mut pointer);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let area = monitor.rcWork;
        // Created on the right screen first, so that Windows knows its scaling.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            CLASS,
            w!("NovaGlance"),
            WS_POPUP,
            area.left,
            area.top,
            100,
            100,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return;
        }
        APP.window.set(window);
        let margin = 12 * GetDpiForWindow(window) as i32 / 96;
        let width = (WIDTH * GetDpiForWindow(window) as f32 / 96.0) as i32;
        let mut panel = Panel::new();
        panel.animated = paint::animations_wanted();
        panel.left = area.right - width - margin;
        panel.bottom = area.bottom - margin;
        APP.panel.set(panel);
        update(window);
        theme(window);
        place(window, &APP.panel.get(), paint::now());
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
    }
}

/// Lets the panel slide away. It is destroyed once it is gone.
pub fn close() {
    let window = APP.window.get();
    if !window.is_null() {
        let mut panel = APP.panel.get();
        panel.closing = true;
        APP.panel.set(panel);
        sync(window);
    }
}

pub fn destroy() {
    let window = APP.window.get();
    if !window.is_null() {
        // SAFETY: as in `open`.
        unsafe {
            DestroyWindow(window);
        }
    }
}

/// Brings the window in line with what is now known.
pub fn update(window: HWND) {
    let link = APP.session.get().link;
    // SAFETY: the title, which screen readers announce, is zero-terminated.
    unsafe {
        SetWindowTextW(window, view::tooltip(link).units().as_ptr());
    }
    sync(window);
}

pub fn theme(window: HWND) {
    let scheme = paint::scheme();
    let dark = scheme.dark as i32;
    let corners = DWMWCP_ROUND;
    // SAFETY: both values are 4 bytes. Windows 10 ignores the second.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            4,
        );
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corners).cast(),
            4,
        );
    }
    paint::repaint(window);
}

/// Pointer position in layout pixels.
fn pointer(window: HWND, l: LPARAM) -> (f32, f32) {
    // SAFETY: no pointers involved.
    let scale = unsafe { GetDpiForWindow(window) } as f32 / 96.0;
    let x = (l & 0xFFFF) as i16 as f32 / scale;
    let y = (l >> 16) as i16 as f32 / scale;
    (if lang::now().rtl { WIDTH - x } else { x }, y)
}

fn slider_position(setting: Setting, x: f32) -> usize {
    let last = setting.values().len() - 1;
    let along = (x - TRACK_LEFT) / TRACK_WIDTH * last as f32;
    // Casting a negative number gives 0.
    ((along + 0.5) as usize).min(last)
}

fn target_at(x: f32, y: f32) -> Target {
    if APP.options_open.get() {
        if BACK.contains(x, y) {
            return Target::Options;
        }
        if let Some(row) = ROWS.iter().find(|row| row.1.contains(x, y)) {
            return row.0;
        }
        return (0..=lang::ALL.len())
            .find(|&choice| language(choice).contains(x, y))
            .map_or(Target::Nothing, Target::Language);
    }
    if OPTIONS.contains(x, y) {
        return Target::Options;
    }
    if REFRESH.contains(x, y) {
        return Target::Refresh;
    }
    let session = APP.session.get();
    if !session.connected() && QUIT.contains(x, y) {
        return Target::Quit;
    }
    for setting in Setting::ALL {
        let (top, height) = row(setting);
        let Some(value) = session.value(setting) else {
            continue;
        };
        if !Rect::new(16.0, top, 368.0, height).contains(x, y) {
            continue;
        }
        if is_slider(setting) {
            // The label above the track does not count.
            if y > top + 22.0 {
                return Target::Value(setting, slider_position(setting, x));
            }
        } else if setting == Setting::Limiter {
            return Target::Value(setting, 1 - setting.position(value));
        } else {
            for position in 0..setting.values().len() {
                if button(setting, position).contains(x, y) {
                    return Target::Value(setting, position);
                }
            }
        }
    }
    Target::Nothing
}

fn hover(window: HWND, target: Target) {
    // Sliders look the same under the pointer, so they need no repaint.
    let target = match target {
        Target::Value(setting, _) if is_slider(setting) => Target::Nothing,
        other => other,
    };
    if APP.hover.replace(target) != target {
        sync(window);
    }
}

fn press(window: HWND, target: Target) {
    match target {
        Target::Refresh => {
            let mut panel = APP.panel.get();
            if panel.animated {
                panel.turn = Motion::still(0.0);
                panel.turn.aim(360.0, paint::now(), 700);
                APP.panel.set(panel);
            }
            sync(window);
            crate::refresh();
        }
        Target::Quit => crate::quit(),
        Target::Options => show_options(window, !APP.options_open.get()),
        Target::Startup => {
            crate::change_startup(!APP.startup.get());
            sync(window);
        }
        Target::Daily => {
            crate::change_daily(!APP.daily.get());
            sync(window);
        }
        Target::Update => crate::update_picked(),
        Target::Language(choice) => crate::change_language(choice),
        Target::Value(setting, position) if is_slider(setting) => {
            APP.focus.set(None);
            APP.drag.set(Some((setting, position)));
            // SAFETY: no pointers involved. Released on button up.
            unsafe { SetCapture(window) };
            sync(window);
        }
        Target::Value(setting, position) => {
            APP.focus.set(None);
            crate::change(setting, setting.values()[position]);
        }
        Target::Nothing => {}
    }
}

fn moved(window: HWND, x: f32, y: f32) {
    if let Some((setting, before)) = APP.drag.get() {
        let position = slider_position(setting, x);
        if position != before {
            APP.drag.set(Some((setting, position)));
            sync(window);
        }
    } else {
        hover(window, target_at(x, y));
    }
}

fn show_options(window: HWND, open: bool) {
    APP.options_open.set(open);
    APP.option_focus.set(None);
    APP.focus.set(None);
    APP.hover.set(Target::Nothing);
    if open {
        APP.startup.set(startup::is_on());
    }
    sync(window);
}

/// Keys on the options page: first the rows, then the languages.
fn options_key(window: HWND, key: VIRTUAL_KEY) {
    // Where the choice "Same as Windows" is; the languages follow.
    const SYSTEM: usize = ROWS.len();
    let last = SYSTEM + lang::ALL.len();
    let at = APP.option_focus.get();
    // SAFETY: no pointers involved.
    let back = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
    let rtl = lang::now().rtl;
    let next = |by: isize| at.map_or(0, |at| at.saturating_add_signed(by).min(last));
    let focus = match key {
        VK_ESCAPE => return show_options(window, false),
        VK_TAB if back => next(-1),
        VK_TAB => next(1),
        VK_LEFT => next(if rtl { 1 } else { -1 }),
        VK_RIGHT => next(if rtl { -1 } else { 1 }),
        VK_DOWN if at.is_some_and(|at| at <= SYSTEM) => next(1),
        VK_UP if at.is_some_and(|at| at <= SYSTEM) => next(-1),
        VK_UP if at.is_some_and(|at| at <= SYSTEM + COLUMNS) => SYSTEM,
        VK_UP => next(-(COLUMNS as isize)),
        VK_DOWN => next(COLUMNS as isize),
        VK_SPACE | VK_RETURN => {
            match at {
                Some(at) if at < SYSTEM => press(window, ROWS[at].0),
                Some(at) => press(window, Target::Language(at - SYSTEM)),
                None => {}
            }
            return;
        }
        _ => return,
    };
    APP.option_focus.set(Some(focus));
    sync(window);
}

/// Arrow keys and space on the setting chosen with Tab.
fn step(by: isize) {
    let Some(setting) = APP.focus.get() else {
        return;
    };
    let Some(value) = APP.session.get().value(setting) else {
        return;
    };
    let last = setting.values().len() - 1;
    let position = setting.position(value).saturating_add_signed(by).min(last);
    crate::change(setting, setting.values()[position]);
}

fn move_focus(window: HWND, back: bool) {
    let count = Setting::COUNT;
    let next = match APP.focus.get() {
        None if back => count - 1,
        None => 0,
        Some(now) => (now as usize + if back { count - 1 } else { 1 }) % count,
    };
    APP.focus.set(Some(Setting::ALL[next]));
    sync(window);
}

pub unsafe extern "system" fn procedure(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => draw_window(window),
        WM_TIMER => frame(window),
        WM_CLOSE => close(),
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: `track` is local and filled in.
            unsafe { TrackMouseEvent(&mut track) };
            let (x, y) = pointer(window, l);
            moved(window, x, y);
        }
        WM_MOUSELEAVE => hover(window, Target::Nothing),
        WM_LBUTTONDOWN => {
            let (x, y) = pointer(window, l);
            press(window, target_at(x, y));
        }
        WM_LBUTTONUP => {
            if let Some((setting, position)) = APP.drag.take() {
                crate::change(setting, setting.values()[position]);
                sync(window);
            }
            // SAFETY: no pointers involved.
            unsafe { ReleaseCapture() };
        }
        WM_CAPTURECHANGED => {
            if APP.drag.take().is_some() {
                sync(window);
            }
        }
        WM_KEYDOWN if APP.options_open.get() => options_key(window, w as VIRTUAL_KEY),
        WM_KEYDOWN => match w as VIRTUAL_KEY {
            VK_ESCAPE => close(),
            VK_F5 => crate::refresh(),
            VK_DOWN => step(-1),
            VK_UP => step(1),
            VK_LEFT => step(if lang::now().rtl { 1 } else { -1 }),
            VK_RIGHT => step(if lang::now().rtl { -1 } else { 1 }),
            VK_SPACE => {
                let on = APP.focus.get().and_then(|s| APP.session.get().value(s));
                step(if on == Some(0) { 1 } else { -1 });
            }
            // SAFETY: no pointers involved.
            VK_TAB => move_focus(window, unsafe { GetKeyState(VK_SHIFT as i32) } < 0),
            _ => {}
        },
        WM_ACTIVATE if w & 0xFFFF == WA_INACTIVE as usize => {
            // SAFETY: no pointers involved.
            APP.dismissed.set(unsafe { GetTickCount64() });
            // Not closed right here: Windows is still switching windows.
            // SAFETY: as above.
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
        }
        WM_SETTINGCHANGE => theme(window),
        WM_DPICHANGED => {
            // SAFETY: for this message, `l` points to the suggested place.
            unsafe {
                let place = &*(l as *const RECT);
                let mut panel = APP.panel.get();
                (panel.left, panel.bottom) = (place.left, place.bottom);
                APP.panel.set(panel);
            }
            sync(window);
        }
        WM_DESTROY => {
            APP.window.set(core::ptr::null_mut());
            APP.hover.set(Target::Nothing);
            APP.drag.set(None);
            APP.focus.set(None);
            APP.options_open.set(false);
            APP.option_focus.set(None);
            APP.panel.set(Panel::new());
            crate::release_memory();
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, msg, w, l) },
    }
    0
}

fn draw_window(window: HWND) {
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
            draw(
                &mut picture,
                paint::scheme(),
                &APP.session.get(),
                &APP.panel.get(),
                paint::now(),
            );
            picture.show(dc);
        }
        EndPaint(window, &ps);
    }
}

/// One line of text.
fn line(p: &Picture, s: &str, r: Rect, size: f32, weight: u32, align: Align, color: u32) {
    let text = Text::new(s);
    p.text(text.units(), r, font(size, weight), align, color, false);
}

fn draw(p: &mut Picture, c: &Scheme, session: &Session, panel: &Panel, now: u64) {
    p.mirrored = lang::now().rtl;
    p.canvas().clear(c.surface);
    // Pages slide in from their own side.
    let page = panel.page.at(now);
    if APP.options_open.get() {
        p.shift = (1.0 - page) * 32.0;
        draw_options(p, c, panel, now);
    } else {
        p.shift = -page * 32.0;
        draw_headset(p, c, session, panel, now);
    }
}

fn draw_options(p: &mut Picture, c: &Scheme, panel: &Panel, now: u64) {
    let words = lang::words();
    let lit = mix(c.surface, c.track, panel.glow(Target::Options, now));
    p.shape(BACK, 20.0, lit);
    // An arrow to where the page came from.
    let arrow = if p.mirrored { 0xE72A } else { 0xE72B };
    p.turned_icon(arrow, BACK, 16.0, 0.0, c.on_surface_variant);
    let title = Rect::new(60.0, 10.0, 320.0, 40.0);
    line(
        p,
        words.options,
        title,
        22.0,
        400,
        Align::Left,
        c.on_surface,
    );

    let focus = APP.option_focus.get();
    for (at, (target, place)) in ROWS.into_iter().enumerate() {
        let lit = if focus == Some(at) {
            1.0
        } else {
            panel.glow(target, now) * 0.5
        };
        p.shape(place, 22.0, mix(c.container, c.track, lit));
        let r = Rect::new(36.0, place.y, 260.0, place.h);
        let switch = place.y - 4.0;
        match target {
            Target::Startup => {
                line(p, words.startup, r, 14.0, 400, Align::Left, c.on_surface);
                draw_switch(p, c, switch, panel.startup.at(now));
            }
            Target::Daily => {
                line(p, words.daily, r, 14.0, 400, Align::Left, c.on_surface);
                draw_switch(p, c, switch, panel.daily.at(now));
            }
            _ => draw_update(p, c, place),
        }
    }

    p.shape(LANGUAGES, 24.0, c.container);
    let r = Rect::new(36.0, LANGUAGES.y + 6.0, 150.0, 26.0);
    line(p, words.language, r, 14.0, 600, Align::Left, c.primary);
    let chosen = APP.language.get();
    for choice in 0..=lang::ALL.len() {
        let r = language(choice);
        let entry = choice.checked_sub(1).map(|index| &lang::ALL[index]);
        let glow = if focus == Some(choice + ROWS.len()) {
            1.0
        } else {
            panel.glow(Target::Language(choice), now)
        };
        let (back, ink) = if choice == chosen {
            (c.secondary_container, c.on_secondary_container)
        } else {
            (c.container, c.on_surface)
        };
        if choice == chosen || glow > 0.0 {
            p.shape(r, 16.0, mix(back, c.track, glow * 0.8));
        }
        let text = Text::new(entry.map_or(words.system, |l| l.name));
        let size = Font {
            language: entry,
            ..font(13.0, if choice == chosen { 600 } else { 400 })
        };
        let inside = Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h);
        p.text(text.units(), inside, size, Align::Center, ink, false);
    }
}

/// The button that looks for a new version, and what is known about one.
fn draw_update(p: &mut Picture, c: &Scheme, place: Rect) {
    let words = lang::words();
    let (label, ink, news) = match APP.update.get() {
        Update::Unknown => (words.check, c.on_surface, Text::new("")),
        Update::Checking => (words.check, c.on_surface, Text::new(words.checking)),
        Update::Latest => (words.check, c.on_surface, Text::new(words.latest)),
        Update::Failed => (words.check, c.on_surface, Text::new(words.later)),
        Update::Newer(version) => (words.update, c.primary, view::version(version)),
    };
    let left = Rect::new(36.0, place.y, 186.0, place.h);
    line(p, label, left, 14.0, 400, Align::Left, ink);
    let right = Rect::new(RIGHT - 138.0, place.y, 138.0, place.h);
    let size = font(13.0, 600);
    p.text(news.units(), right, size, Align::Right, c.primary, false);
}

fn draw_headset(p: &mut Picture, c: &Scheme, session: &Session, panel: &Panel, now: u64) {
    let words = lang::words();
    let battery = battery(session);
    let logo = Logo {
        size: 32.0,
        battery: battery.map(|_| panel.level.at(now)),
        cups: logo::WIDE,
        frame: c.on_surface,
        charge: if battery.is_some_and(|b| b <= LOW) {
            c.error
        } else {
            c.primary
        },
        empty: c.on_surface_variant,
    };
    p.logo(20.0, 14.0, logo);
    let title = Rect::new(64.0, 10.0, 230.0, 40.0);
    let name = "Arctis Nova 5";
    line(p, name, title, 22.0, 400, Align::Left, c.on_surface);
    let lit = mix(c.surface, c.track, panel.glow(Target::Options, now));
    p.shape(OPTIONS, 20.0, lit);
    // U+E713 is a cogwheel and U+E72C the refresh arrow.
    p.turned_icon(0xE713, OPTIONS, 18.0, 0.0, c.on_surface_variant);
    let lit = mix(c.surface, c.track, panel.glow(Target::Refresh, now));
    p.shape(REFRESH, 20.0, lit);
    let turn = panel.turn.at(now) % 360.0;
    p.turned_icon(0xE72C, REFRESH, 18.0, turn, c.on_surface_variant);

    let Link::Dongle(Radio::Connected { battery, power }) = session.link else {
        let (headline, advice) = view::problem(session.link);
        p.shape(Rect::new(16.0, 60.0, 368.0, 132.0), 28.0, c.container);
        let r = Rect::new(36.0, 78.0, 328.0, 30.0);
        line(p, headline, r, 20.0, 600, Align::Left, c.on_surface);
        let r = Rect::new(36.0, 112.0, 328.0, 66.0);
        let (text, size) = (Text::new(advice), font(15.0, 400));
        let ink = c.on_surface_variant;
        p.text(text.units(), r, size, Align::Left, ink, true);
        let glow = panel.glow(Target::Quit, now);
        p.shape(QUIT, 18.0, mix(c.secondary_container, c.track, glow));
        let ink = c.on_secondary_container;
        line(p, words.quit, QUIT, 14.0, 600, Align::Center, ink);
        return;
    };

    // Battery.
    let low = battery <= LOW && matches!(power, Power::Battery | Power::Unknown);
    let (card, ink, bar) = if low {
        (c.error_container, c.on_error_container, c.error)
    } else {
        (c.primary_container, c.on_primary_container, c.primary)
    };
    p.shape(Rect::new(16.0, 60.0, 368.0, 136.0), 28.0, card);
    let photo = Rect::new(254.0, 66.0, 118.0, 124.0);
    p.photo(photo, &HEADSET, panel.fade.at(now));
    let shown = panel.level.at(now);
    let level = Text::new("").number((shown + 0.5) as u16).str("%");
    let r = Rect::new(36.0, 66.0, 206.0, 64.0);
    p.text(level.units(), r, font(54.0, 600), Align::Left, ink, false);
    let r = Rect::new(36.0, 130.0, 206.0, 24.0);
    let state = if low {
        words.charge_soon
    } else {
        view::power(power)
    };
    line(p, state, r, 15.0, 600, Align::Left, ink);
    let bar_width = 206.0;
    let filled = bar_width * shown / 100.0;
    // Material's progress bar: a gap between both parts and a dot at the end.
    if filled + 12.0 < bar_width {
        let rest = Rect::new(36.0 + filled + 4.0, 166.0, bar_width - filled - 4.0, 8.0);
        p.shape(rest, 4.0, mix(card, ink, 0.24));
        let dot = Rect::new(36.0 + bar_width - 6.0, 168.0, 4.0, 4.0);
        p.shape(dot, 2.0, bar);
    }
    if shown >= 0.5 {
        p.shape(Rect::new(36.0, 166.0, filled.max(8.0), 8.0), 4.0, bar);
    }

    // Settings.
    p.shape(Rect::new(16.0, 206.0, 368.0, 382.0), 24.0, c.container);
    if let Some(setting) = APP.focus.get() {
        let highlight = Rect::new(20.0, panel.focus.at(now), 360.0, row(setting).1);
        p.shape(highlight, 16.0, c.track);
    }
    for setting in Setting::ALL {
        let (top, height) = row(setting);
        let mut value = session.value(setting);
        if let Some((dragged, position)) = APP.drag.get()
            && dragged == setting
        {
            value = Some(setting.values()[position]);
        }
        let is_switch = setting == Setting::Limiter;
        let label_height = if is_switch { height } else { 26.0 };
        let has_value = is_slider(setting) || value.is_none();
        let width = match (has_value, is_switch) {
            (true, _) => 224.0,
            (_, true) => 260.0,
            _ => 328.0,
        };
        let r = Rect::new(36.0, top, width, label_height);
        let label = view::label(setting);
        line(p, label, r, 14.0, 400, Align::Left, c.on_surface);
        if let Some(hint) = value.and_then(|v| view::hint(setting, v)) {
            let r = Rect::new(36.0, top + 24.0, 328.0, 20.0);
            line(p, hint, r, 12.0, 400, Align::Left, c.on_surface_variant);
        }
        if has_value {
            let shown = value.map_or(Text::new(words.unknown), |v| view::value(setting, v));
            let r = Rect::new(264.0, top, 100.0, label_height);
            let ink = c.on_surface_variant;
            p.text(shown.units(), r, font(14.0, 600), Align::Right, ink, false);
        }
        if value.is_none() {
            continue;
        }
        let position = panel.settings[setting as usize].at(now);
        match setting {
            Setting::Limiter => draw_switch(p, c, top - 2.0, position),
            _ if is_slider(setting) => draw_slider(p, c, setting, top, position),
            _ => draw_buttons(p, c, setting, position, panel, now),
        }
    }

    // Measured battery life.
    p.shape(Rect::new(16.0, 598.0, 368.0, 66.0), 24.0, c.container);
    let (hours, basis) = APP.life.get().describe();
    let r = Rect::new(36.0, 608.0, 214.0, 22.0);
    line(p, words.life, r, 14.0, 400, Align::Left, c.on_surface);
    let (r, ink) = (Rect::new(254.0, 608.0, 110.0, 22.0), c.on_surface_variant);
    p.text(hours.units(), r, font(14.0, 600), Align::Right, ink, false);
    let r = Rect::new(36.0, 632.0, 328.0, 20.0);
    p.text(basis.units(), r, font(12.0, 400), Align::Left, ink, false);
}

fn draw_slider(p: &mut Picture, c: &Scheme, setting: Setting, top: f32, position: f32) {
    let last = setting.values().len() - 1;
    let along = TRACK_WIDTH * position / last as f32;
    let middle = top + 38.0;
    let end = TRACK_LEFT + TRACK_WIDTH;
    let handle = TRACK_LEFT + along;
    let track = if APP.focus.get() == Some(setting) {
        c.secondary_container
    } else {
        c.track
    };
    // Material's slider: two parts with a gap around a slim handle.
    if handle + 7.0 < end {
        let rest = Rect::new(handle + 6.0, middle - 4.0, end + 2.0 - handle - 6.0, 8.0);
        p.shape(rest, 4.0, track);
    }
    if handle - 7.0 > TRACK_LEFT {
        let filled = Rect::new(TRACK_LEFT - 2.0, middle - 4.0, along - 4.0, 8.0);
        p.shape(filled, 4.0, c.primary);
    }
    p.shape(
        Rect::new(handle - 2.0, middle - 11.0, 4.0, 22.0),
        2.0,
        c.primary,
    );
}

fn draw_buttons(
    p: &mut Picture,
    c: &Scheme,
    setting: Setting,
    chosen: f32,
    panel: &Panel,
    now: u64,
) {
    let count = setting.values().len();
    for position in 0..count {
        let glow = panel.glow(Target::Value(setting, position), now);
        if glow > 0.0 {
            p.shape(
                button(setting, position),
                16.0,
                mix(c.container, c.track, glow),
            );
        }
    }
    // The chosen one's background glides between the buttons.
    let first = button(setting, 0);
    let pill = Rect::new(first.x + chosen * first.w, first.y, first.w, first.h);
    p.shape(pill, 16.0, c.secondary_container);
    for (position, &value) in setting.values().iter().enumerate() {
        let away = (position as f32 - chosen).max(chosen - position as f32);
        let ink = mix(c.on_secondary_container, c.on_surface_variant, away);
        let text = view::value(setting, value);
        let r = button(setting, position);
        let inside = Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h);
        p.text(
            text.units(),
            inside,
            font(13.0, 600),
            Align::Center,
            ink,
            false,
        );
    }
}

/// `on` runs from 0 to 1 as the switch moves.
fn draw_switch(p: &mut Picture, c: &Scheme, top: f32, on: f32) {
    let r = Rect::new(RIGHT - 52.0, top + 10.0, 52.0, 32.0);
    p.shape(r, 16.0, mix(c.on_surface_variant, c.primary, on));
    let inside = Rect::new(r.x + 2.0, r.y + 2.0, 48.0, 28.0);
    p.shape(inside, 14.0, mix(c.track, c.primary, on));
    let size = 16.0 + 8.0 * on;
    let middle = r.x + 16.0 + 20.0 * on;
    let knob = Rect::new(middle - size / 2.0, r.y + 16.0 - size / 2.0, size, size);
    p.shape(knob, size / 2.0, mix(c.on_surface_variant, c.container, on));
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::update::Version;

    /// The panel in the language in use: the headset, the options, and the
    /// panel without a headset, which has the longest texts.
    pub fn picture(c: &Scheme) -> Vec<Picture> {
        let session = crate::session::tests::connected();
        let still = |p: &mut Panel| {
            p.fade = Motion::still(1.0);
            p.level = Motion::still(72.0);
            p.startup = Motion::still(1.0);
            p.daily = Motion::still(1.0);
            for setting in Setting::ALL {
                let at = setting.position(session.value(setting).unwrap());
                p.settings[setting as usize] = Motion::still(at as f32);
            }
        };
        let mut pictures = Vec::new();
        let states = [
            Update::Unknown,
            Update::Checking,
            Update::Latest,
            Update::Failed,
            Update::Newer(Version(0x0A0A0A)),
        ];
        for (options, update) in [(false, Update::Unknown)]
            .into_iter()
            .chain(states.map(|state| (true, state)))
        {
            APP.options_open.set(options);
            APP.update.set(update);
            let mut panel = Panel::new();
            still(&mut panel);
            panel.page = Motion::still(options as u8 as f32);
            let height = height(&session) as i32;
            let mut p = Picture::new(WIDTH as i32, height, 1.0).unwrap();
            draw(&mut p, c, &session, &panel, 0);
            pictures.push(p);
        }
        APP.options_open.set(false);
        for link in [
            Link::NoDongle,
            Link::NoAnswer,
            Link::Dongle(Radio::NotPaired),
            Link::Dongle(Radio::HeadsetOff),
        ] {
            let mut away = Session::new();
            away.link = link;
            let mut p = Picture::new(WIDTH as i32, HEIGHT_AWAY as i32, 1.0).unwrap();
            draw(&mut p, c, &away, &Panel::new(), 0);
            pictures.push(p);
        }
        pictures
    }
}
