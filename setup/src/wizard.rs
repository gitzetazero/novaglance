//! The wizard's window and pages.

use std::cell::RefCell;
use std::mem::zeroed;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, channel};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

use crate::anim::Motion;
use crate::canvas::{Rect, mix};
use crate::install::{Choices, Place, wide};
use crate::lang;
use crate::logo::{self, Logo};
use crate::paint::{self, Align, Font, Photo, Picture, Scheme, font};

const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 600.0;
/// The side with the headset, and the left edge of the other side.
const HERO: Rect = Rect::new(16.0, 16.0, 320.0, 568.0);
const LEFT: f32 = 368.0;
const WIDE: f32 = 468.0;
const EXIT: Rect = Rect::new(804.0, 20.0, 36.0, 36.0);
const MAIN: Rect = Rect::new(656.0, 532.0, 180.0, 44.0);
const SECOND: Rect = Rect::new(504.0, 532.0, 140.0, 44.0);
const STARTUP: Rect = Rect::new(LEFT, 116.0, WIDE, 80.0);
const DESKTOP: Rect = Rect::new(LEFT, 208.0, WIDE, 64.0);
const FOLDER: Rect = Rect::new(LEFT, 284.0, WIDE, 80.0);
const COLUMNS: usize = 4;
/// Installing takes a blink; the bar takes long enough to be seen.
const WORK_MS: u32 = 1_600;

/// The headsets that NovaGlance works with and was tested on. The app finds the
/// connected one by itself, so the choice need not be stored.
static MODELS: &[(&str, Photo)] = &[(
    "Arctis Nova 5",
    Photo::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/headset-small.bin"
    ))),
)];

static HEADSET: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/headset-large.bin"));

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Language,
    Headset,
    Options,
    Working,
    Done,
    Failed,
    AskRemove,
    Removed,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Exit,
    Language(usize),
    Model(usize),
    Startup,
    Desktop,
    Main,
    Second,
}

struct Wizard {
    place: Place,
    removing: bool,
    page: Page,
    /// Runs from 0 to 1 as a page comes in, from the right or the left.
    entry: Motion,
    from: f32,
    language: usize,
    /// Which of `MODELS`.
    model: usize,
    startup: bool,
    desktop: bool,
    startup_knob: Motion,
    desktop_knob: Motion,
    progress: Motion,
    work: Option<Receiver<bool>>,
    hover: Option<Target>,
    /// Chosen with the keyboard.
    focus: Option<Target>,
    animated: bool,
    began: u64,
    headset: Option<Sprite>,
}

thread_local! {
    static WIZARD: RefCell<Option<Wizard>> = const { RefCell::new(None) };
}

fn language_place(index: usize) -> Rect {
    let (column, line) = (index % COLUMNS, index / COLUMNS);
    let left = LEFT + column as f32 * 118.0;
    Rect::new(left, 112.0 + line as f32 * 40.0, 114.0, 36.0)
}

fn model_place(index: usize) -> Rect {
    Rect::new(LEFT, 116.0 + index as f32 * 128.0, WIDE, 116.0)
}

fn place_of(target: Target) -> Rect {
    match target {
        Target::Exit => EXIT,
        Target::Language(index) => language_place(index),
        Target::Model(index) => model_place(index),
        Target::Startup => STARTUP,
        Target::Desktop => DESKTOP,
        Target::Main => MAIN,
        Target::Second => SECOND,
    }
}

impl Wizard {
    fn new(place: Place, removing: bool) -> Self {
        let now = paint::now();
        let saved = place.saved_language();
        let language = if saved.is_empty() {
            lang::of_windows()
        } else {
            lang::find(&saved)
        };
        lang::choose(language);
        let mut entry = Motion::still(0.0);
        entry.aim(1.0, now, 500);
        Wizard {
            place,
            removing,
            page: if removing {
                Page::AskRemove
            } else {
                Page::Language
            },
            entry,
            from: 1.0,
            language,
            model: 0,
            startup: true,
            desktop: false,
            startup_knob: Motion::still(1.0),
            desktop_knob: Motion::still(0.0),
            progress: Motion::still(0.0),
            work: None,
            hover: None,
            focus: None,
            animated: paint::animations_wanted(),
            began: now,
            headset: None,
        }
    }

    /// Everything that can be pressed on this page, in keyboard order.
    fn targets(&self) -> Vec<Target> {
        let mut all: Vec<Target> = match self.page {
            Page::Language => (0..lang::ALL.len()).map(Target::Language).collect(),
            Page::Headset => (0..MODELS.len()).map(Target::Model).collect(),
            Page::Options => vec![Target::Startup, Target::Desktop],
            _ => vec![],
        };
        if self.buttons().1.is_some() {
            all.push(Target::Second);
        }
        if self.buttons().0.is_some() {
            all.push(Target::Main);
        }
        if self.page != Page::Working {
            all.push(Target::Exit);
        }
        all
    }

    /// The words on the main and the second button.
    fn buttons(&self) -> (Option<&'static str>, Option<&'static str>) {
        let w = lang::words();
        match self.page {
            Page::Language => (Some(w.next), None),
            Page::Headset => (Some(w.next), Some(w.back)),
            Page::Options => (Some(w.install), Some(w.back)),
            Page::Working => (None, None),
            Page::Done => (Some(w.launch), Some(w.close)),
            Page::Failed => (Some(w.retry), Some(w.close)),
            Page::AskRemove => (Some(w.remove), Some(w.cancel)),
            Page::Removed => (Some(w.close), None),
        }
    }

    fn turn_to(&mut self, page: Page, from: f32) {
        self.page = page;
        self.from = from;
        self.focus = None;
        self.hover = None;
        self.entry = Motion::still(0.0);
        self.entry
            .aim(1.0, paint::now(), if self.animated { 380 } else { 0 });
    }

    fn start_work(&mut self) {
        self.turn_to(Page::Working, 1.0);
        self.progress = Motion::still(0.0);
        self.progress.aim(1.0, paint::now(), WORK_MS);
        let (send, receive) = channel();
        self.work = Some(receive);
        let place = self.place.clone();
        let removing = self.removing;
        let choices = Choices {
            // Follows Windows unless something else was picked.
            language: if self.language == lang::of_windows() {
                ""
            } else {
                lang::ALL[self.language].tag
            },
            startup: self.startup,
            desktop: self.desktop,
        };
        std::thread::spawn(move || {
            // SAFETY: starts COM for this thread, for the shortcuts.
            unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
            let result = if removing {
                place.uninstall()
            } else {
                place.install(choices)
            };
            let _ = send.send(result.is_ok());
        });
    }

    /// Goes on once the work is done and the bar is full.
    fn check_work(&mut self) {
        if self.page != Page::Working || self.progress.moving(paint::now()) {
            return;
        }
        let Some(Ok(success)) = self.work.as_ref().map(|work| work.try_recv()) else {
            return;
        };
        self.work = None;
        let next = match (success, self.removing) {
            (false, _) => Page::Failed,
            (true, false) => Page::Done,
            (true, true) => Page::Removed,
        };
        self.turn_to(next, 1.0);
    }

    /// Returns whether the window should close.
    fn press(&mut self, target: Target) -> bool {
        let now = paint::now();
        let ms = if self.animated { 200 } else { 0 };
        match (target, self.page) {
            (Target::Exit, _) => return self.page != Page::Working,
            (Target::Language(index), _) => {
                self.language = index;
                lang::choose(index);
            }
            (Target::Model(index), _) => self.model = index,
            (Target::Startup, _) => {
                self.startup = !self.startup;
                self.startup_knob.aim(self.startup as u8 as f32, now, ms);
            }
            (Target::Desktop, _) => {
                self.desktop = !self.desktop;
                self.desktop_knob.aim(self.desktop as u8 as f32, now, ms);
            }
            (Target::Main, Page::Language) => self.turn_to(Page::Headset, 1.0),
            (Target::Main, Page::Headset) => self.turn_to(Page::Options, 1.0),
            (Target::Second, Page::Headset) => self.turn_to(Page::Language, -1.0),
            (Target::Main, Page::Options | Page::Failed | Page::AskRemove) => self.start_work(),
            (Target::Main, Page::Done) => {
                let _ = Command::new(self.place.program()).spawn();
                return true;
            }
            (Target::Second, Page::Options) => self.turn_to(Page::Headset, -1.0),
            (Target::Main | Target::Second, Page::Working) => {}
            (Target::Main | Target::Second, _) => return true,
        }
        false
    }

    /// Returns whether the window should close.
    fn key(&mut self, key: VIRTUAL_KEY, shift: bool) -> bool {
        let all = self.targets();
        let at = self.focus.and_then(|f| all.iter().position(|&t| t == f));
        let sideways = if lang::now().rtl { -1 } else { 1 };
        let step = match key {
            VK_ESCAPE => return self.press(Target::Exit),
            VK_RETURN | VK_SPACE => {
                let main = (key == VK_RETURN).then_some(Target::Main);
                return match self.focus.or(main) {
                    Some(target) => self.press(target),
                    None => false,
                };
            }
            VK_TAB if shift => -1,
            VK_TAB => 1,
            VK_LEFT => -sideways,
            VK_RIGHT => sideways,
            VK_UP if self.page == Page::Language => -(COLUMNS as isize),
            VK_DOWN if self.page == Page::Language => COLUMNS as isize,
            VK_UP => -1,
            VK_DOWN => 1,
            _ => return false,
        };
        if all.is_empty() {
            return false;
        }
        let last = all.len() - 1;
        let next = match at {
            // Tab leaves the long list of languages at once.
            Some(at) if key == VK_TAB && matches!(all[at], Target::Language(_)) && !shift => {
                all.iter().position(|&t| t == Target::Main).unwrap_or(last)
            }
            Some(at) if key == VK_TAB => {
                (at as isize + step).rem_euclid(all.len() as isize) as usize
            }
            Some(at) => at.saturating_add_signed(step).min(last),
            None if self.page == Page::Language => self.language,
            None => 0,
        };
        self.focus = Some(all[next]);
        false
    }
}

/// The headset at its final size, ready to be drawn between two rows of
/// pixels, so that it floats smoothly.
struct Sprite {
    width: usize,
    height: usize,
    /// Blue, green, red, opacity; colours multiplied by the opacity.
    pixels: Vec<[f32; 4]>,
}

impl Sprite {
    fn new(data: &[u8], height: usize) -> Self {
        let number = |at: usize| data[at] as usize | (data[at + 1] as usize) << 8;
        let (from_w, from_h) = (number(0), number(2));
        let from = &data[4..];
        let step = from_h as f32 / height as f32;
        let width = (from_w as f32 / step) as usize;
        let mut pixels = Vec::with_capacity(width * height);
        let span = |at: usize, end: usize| {
            let start = ((at as f32 * step) as usize).min(end - 1);
            start..(((at + 1) as f32 * step) as usize).clamp(start + 1, end)
        };
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0.0; 4];
                let (rows, columns) = (span(y, from_h), span(x, from_w));
                let count = (rows.len() * columns.len()) as f32;
                for row in rows {
                    for column in columns.clone() {
                        let at = (row * from_w + column) * 4;
                        for (sum, &value) in sum.iter_mut().zip(&from[at..at + 4]) {
                            *sum += value as f32 / count;
                        }
                    }
                }
                pixels.push(sum);
            }
        }
        Sprite {
            width,
            height,
            pixels,
        }
    }

    fn draw(&self, p: &mut Picture, left: usize, top: f32) {
        let part = top.fract();
        let top = top as usize;
        let empty = [0.0; 4];
        let canvas = p.canvas();
        for y in 0..=self.height {
            for x in 0..self.width {
                let row = |y: usize| self.pixels.get(y * self.width + x).unwrap_or(&empty);
                let here = if y < self.height { row(y) } else { &empty };
                let above = if y > 0 { row(y - 1) } else { &empty };
                let mixed: [f32; 4] =
                    std::array::from_fn(|i| here[i] * (1.0 - part) + above[i] * part);
                if mixed[3] <= 0.0 {
                    continue;
                }
                let at = (top + y) * canvas.width + left + x;
                let Some(pixel) = canvas.pixels.get_mut(at) else {
                    continue;
                };
                let keep = 1.0 - mixed[3] / 255.0;
                let blend = |i: usize| {
                    let under = (*pixel >> (8 * i) & 255) as f32;
                    ((mixed[i] + under * keep) as u32).min(255) << (8 * i)
                };
                *pixel = blend(0) | blend(1) | blend(2);
            }
        }
    }
}

/// One line, or several from the top.
fn text(p: &Picture, s: &str, r: Rect, f: Font, align: Align, color: u32, wrap: bool) {
    let units: Vec<u16> = s.encode_utf16().collect();
    p.text(&units, r, f, align, color, wrap);
}

fn draw(p: &mut Picture, c: &Scheme, w: &mut Wizard, now: u64) {
    p.mirrored = lang::now().rtl;
    p.canvas().clear(c.surface);
    draw_hero(p, c, w, now);

    let glow = |target: Target| (w.hover == Some(target) || w.focus == Some(target)) as u8 as f32;
    if w.page != Page::Working {
        p.shape(EXIT, 18.0, mix(c.surface, c.track, glow(Target::Exit)));
        p.turned_icon(0xE8BB, EXIT, 12.0, 0.0, c.on_surface_variant);
    }

    // The page slides in and appears.
    let entry = w.entry.at(now);
    p.shift = (1.0 - entry) * 36.0 * w.from;
    let ink = |color: u32| mix(c.surface, color, entry);
    let words = lang::words();
    let left = Align::Left;
    let heading = |p: &Picture, s: &str| {
        let r = Rect::new(LEFT, 44.0, 424.0, 44.0);
        text(p, s, r, font(28.0, 600), left, ink(c.on_surface), false);
    };
    match w.page {
        Page::Language => {
            heading(p, words.choose);
            for (index, language) in lang::ALL.iter().enumerate() {
                let r = language_place(index);
                let chosen = index == w.language;
                let back = if chosen { c.primary } else { c.surface };
                let lit = glow(Target::Language(index)) * if chosen { 0.25 } else { 1.0 };
                if chosen || lit > 0.0 {
                    p.shape(r, 18.0, ink(mix(back, c.track, lit)));
                }
                let color = if chosen { c.surface } else { c.on_surface };
                let f = Font {
                    language: Some(language),
                    ..font(14.0, if chosen { 600 } else { 400 })
                };
                let inside = Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h);
                text(
                    p,
                    language.name,
                    inside,
                    f,
                    Align::Center,
                    ink(color),
                    false,
                );
            }
        }
        Page::Headset => {
            heading(p, words.choose_headset);
            for (index, (name, photo)) in MODELS.iter().enumerate() {
                let r = model_place(index);
                let chosen = index == w.model;
                let (back, front) = if chosen {
                    (c.primary_container, c.on_primary_container)
                } else {
                    (c.container, c.on_surface)
                };
                let lit = glow(Target::Model(index)) * 0.4;
                p.shape(r, 28.0, ink(mix(back, c.track, lit)));
                p.photo(Rect::new(r.x + 20.0, r.y + 10.0, 96.0, 96.0), photo, entry);
                let line = Rect::new(r.x + 136.0, r.y, 250.0, r.h);
                text(p, name, line, font(20.0, 600), left, ink(front), false);
                if chosen {
                    let mark = Rect::new(r.x + r.w - 56.0, r.y + 42.0, 32.0, 32.0);
                    p.shape(mark, 16.0, ink(c.primary));
                    p.turned_icon(0xE73E, mark, 15.0, 0.0, ink(c.surface));
                }
            }
        }
        Page::Options => {
            heading(p, words.options);
            let card = |target| ink(mix(c.container, c.track, glow(target)));
            for (target, label, tip, knob) in [
                (
                    Target::Startup,
                    words.startup,
                    words.startup_tip,
                    w.startup_knob,
                ),
                (Target::Desktop, words.desktop, "", w.desktop_knob),
            ] {
                let r = place_of(target);
                p.shape(r, 24.0, card(target));
                let high = if tip.is_empty() { r.h } else { 26.0 };
                let top = if tip.is_empty() { r.y } else { r.y + 14.0 };
                let place = Rect::new(r.x + 24.0, top, 350.0, high);
                text(
                    p,
                    label,
                    place,
                    font(16.0, 600),
                    left,
                    ink(c.on_surface),
                    false,
                );
                if !tip.is_empty() {
                    let place = Rect::new(r.x + 24.0, r.y + 41.0, 350.0, 24.0);
                    let color = ink(c.on_surface_variant);
                    text(p, tip, place, font(13.0, 400), left, color, false);
                }
                draw_switch(p, c, r, knob.at(now), entry);
            }
            p.shape(FOLDER, 24.0, ink(c.container));
            let r = Rect::new(FOLDER.x + 24.0, FOLDER.y + 14.0, 420.0, 26.0);
            text(
                p,
                words.folder,
                r,
                font(16.0, 600),
                left,
                ink(c.on_surface),
                false,
            );
            let r = Rect::new(FOLDER.x + 24.0, FOLDER.y + 41.0, 420.0, 24.0);
            let path = w.place.folder.display().to_string();
            let f = Font {
                language: Some(&lang::ALL[0]),
                ..font(13.0, 400)
            };
            text(p, &path, r, f, left, ink(c.on_surface_variant), false);
        }
        Page::Working => {
            if !w.removing {
                heading(p, words.installing);
            }
            let r = Rect::new(LEFT, 280.0, WIDE, 12.0);
            let filled = (WIDE * w.progress.at(now)).max(12.0);
            p.shape(r, 6.0, ink(c.container));
            p.shape(Rect::new(LEFT, 280.0, filled, 12.0), 6.0, ink(c.primary));
        }
        page => {
            let failed = page == Page::Failed;
            let (title, more) = match page {
                Page::Done => (words.done, words.done_tip),
                Page::AskRemove => (words.remove_title, words.remove_tip),
                Page::Removed => (words.removed, ""),
                _ => (words.failed, ""),
            };
            // A badge that pops up.
            let size = 88.0 * (0.6 + 0.4 * entry);
            let x = LEFT + 44.0 - size / 2.0;
            let badge = Rect::new(x, 188.0 - size / 2.0, size, size);
            let (back, front, icon) = match page {
                Page::Done | Page::Removed => (c.primary, c.surface, 0xE73E),
                Page::AskRemove => (c.secondary_container, c.on_secondary_container, 0xE74D),
                _ => (c.error_container, c.on_error_container, 0xE783),
            };
            p.shape(badge, size / 2.0, ink(back));
            p.turned_icon(icon, badge, size * 0.42, 0.0, ink(front));
            let r = Rect::new(LEFT, 252.0, WIDE, 44.0);
            let color = if failed { c.error } else { c.on_surface };
            text(p, title, r, font(28.0, 600), left, ink(color), false);
            let r = Rect::new(LEFT, 304.0, WIDE - 20.0, 100.0);
            text(
                p,
                more,
                r,
                font(16.0, 400),
                left,
                ink(c.on_surface_variant),
                true,
            );
        }
    }

    let (main, second) = w.buttons();
    for (target, words, back, front) in [
        (Target::Second, second, c.surface, c.primary),
        (Target::Main, main, c.primary, c.surface),
    ] {
        let Some(words) = words else {
            continue;
        };
        let r = place_of(target);
        let toward = if target == Target::Main {
            c.on_surface
        } else {
            c.track
        };
        let share = if target == Target::Main { 0.18 } else { 1.0 };
        let back = mix(back, toward, glow(target) * share);
        p.shape(r, 22.0, ink(back));
        let inside = Rect::new(r.x + 14.0, r.y, r.w - 28.0, r.h);
        text(
            p,
            words,
            inside,
            font(15.0, 600),
            Align::Center,
            ink(front),
            false,
        );
    }
    p.shift = 0.0;
}

fn draw_switch(p: &mut Picture, c: &Scheme, card: Rect, on: f32, entry: f32) {
    let ink = |color: u32| mix(c.surface, color, entry);
    let r = Rect::new(
        card.x + card.w - 76.0,
        card.y + (card.h - 32.0) / 2.0,
        52.0,
        32.0,
    );
    p.shape(r, 16.0, ink(mix(c.track, c.primary, on)));
    let size = 16.0 + 8.0 * on;
    let middle = r.x + 16.0 + 20.0 * on;
    let knob = Rect::new(middle - size / 2.0, r.y + 16.0 - size / 2.0, size, size);
    p.shape(
        knob,
        size / 2.0,
        ink(mix(c.on_surface_variant, c.surface, on)),
    );
}

fn draw_hero(p: &mut Picture, c: &Scheme, w: &mut Wizard, now: u64) {
    p.shape(HERO, 28.0, c.primary_container);
    let seconds = if w.animated {
        (now - w.began) as f32 / 1_000.0
    } else {
        1.0
    };
    // Waves of sound that spread from behind the headset.
    let middle = (HERO.x + HERO.w / 2.0, 236.0);
    for wave in 0..3 {
        let part = (seconds / 4.5 + wave as f32 / 3.0).fract();
        let size = 90.0 + part * 210.0;
        let strength = (1.0 - part) * 0.16;
        let r = Rect::new(middle.0 - size / 2.0, middle.1 - size / 2.0, size, size);
        p.shape(r, size / 2.0, mix(c.primary_container, c.primary, strength));
    }
    let scale = p.canvas().width as f32 / WIDTH;
    let height = (286.0 * scale) as usize;
    if w.headset.as_ref().is_none_or(|s| s.height != height) {
        w.headset = Some(Sprite::new(HEADSET, height));
    }
    if let Some(headset) = &w.headset {
        let x = if p.mirrored {
            WIDTH - middle.0
        } else {
            middle.0
        };
        let left = x * scale - headset.width as f32 / 2.0;
        // Rises into place, then floats.
        let rise = (1.0 - (seconds / 0.9).min(1.0)).powi(3) * 40.0;
        let float = (seconds * 1.6).sin() * 7.0;
        let top = (middle.1 + float + rise) * scale - headset.height as f32 / 2.0;
        headset.draw(p, left as usize, top.max(0.0));
    }
    let logo = Logo {
        size: 34.0,
        battery: Some(100.0 * (0.5 - 0.5 * (seconds * 0.7).cos())),
        cups: logo::WIDE,
        frame: c.on_primary_container,
        charge: c.primary,
        empty: c.on_primary_container,
    };
    p.logo(40.0, 424.0, logo);
    let r = Rect::new(84.0, 420.0, 236.0, 42.0);
    let (f, color) = (font(26.0, 600), c.on_primary_container);
    text(p, "NovaGlance", r, f, Align::Left, color, false);
    let r = Rect::new(40.0, 472.0, 272.0, 88.0);
    let tagline = lang::words().tagline;
    text(p, tagline, r, font(15.0, 400), Align::Left, color, true);
}

fn with<T>(change: impl FnOnce(&mut Wizard) -> T) -> Option<T> {
    WIZARD.with_borrow_mut(|w| w.as_mut().map(change))
}

fn scale_of(window: HWND) -> f32 {
    // SAFETY: only reads the window's scaling.
    unsafe { GetDpiForWindow(window) as f32 / 96.0 }
}

/// What is under the pointer, given in layout pixels.
fn target_at(w: &Wizard, x: f32, y: f32) -> Option<Target> {
    let x = if lang::now().rtl { WIDTH - x } else { x };
    let all = w.targets();
    all.into_iter().find(|&t| place_of(t).contains(x, y))
}

fn point(window: HWND, l: LPARAM) -> (f32, f32) {
    let scale = scale_of(window);
    let at = |shift: isize| (l >> shift & 0xFFFF) as i16 as f32 / scale;
    (at(0), at(16))
}

fn close(window: HWND) {
    // SAFETY: called on the window's own thread.
    unsafe {
        DestroyWindow(window);
    }
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with(Wizard::check_work);
            paint::repaint(window);
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(window, l);
            with(|w| {
                let target = target_at(w, x, y);
                if target != w.hover {
                    w.hover = target;
                    w.focus = None;
                }
            });
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: the structure is local and filled in.
            unsafe { TrackMouseEvent(&mut track) };
        }
        WM_MOUSELEAVE => {
            with(|w| w.hover = None);
        }
        WM_LBUTTONUP => {
            let (x, y) = point(window, l);
            let press = |w: &mut Wizard| target_at(w, x, y).is_some_and(|t| w.press(t));
            if with(press) == Some(true) {
                close(window);
            }
        }
        WM_KEYDOWN => {
            // SAFETY: no pointers involved.
            let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
            if with(|w| w.key(wp as VIRTUAL_KEY, shift)) == Some(true) {
                close(window);
            }
        }
        // Everything that is not a button moves the window.
        WM_NCHITTEST => {
            let mut at = POINT {
                x: (l & 0xFFFF) as i16 as i32,
                y: (l >> 16 & 0xFFFF) as i16 as i32,
            };
            // SAFETY: the point is local.
            unsafe { ScreenToClient(window, &mut at) };
            let scale = scale_of(window);
            let (x, y) = (at.x as f32 / scale, at.y as f32 / scale);
            let button = with(|w| target_at(w, x, y).is_some()).unwrap_or(false);
            return if button { HTCLIENT } else { HTCAPTION } as LRESULT;
        }
        WM_CLOSE => {
            if with(|w| w.press(Target::Exit)) != Some(false) {
                close(window);
            }
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            // SAFETY: BeginPaint and EndPaint are paired; structs are local.
            unsafe {
                let mut ps = zeroed();
                let dc = BeginPaint(window, &mut ps);
                let mut r: RECT = zeroed();
                GetClientRect(window, &mut r);
                if let Some(mut picture) = Picture::new(r.right, r.bottom, scale_of(window)) {
                    with(|w| draw(&mut picture, paint::scheme(), w, paint::now()));
                    picture.show(dc);
                }
                EndPaint(window, &ps);
            }
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the suggested place.
            unsafe {
                let r = *(l as *const RECT);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                SetWindowPos(window, null_mut(), r.left, r.top, w, h, SWP_NOZORDER);
            }
        }
        // SAFETY: ends the message loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, msg, wp, l) },
    }
    0
}

pub fn run(place: Place, removing: bool) {
    let wizard = Wizard::new(place, removing);
    WIZARD.set(Some(wizard));
    // SAFETY: plain start-up calls with static strings and local structs.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, std::ptr::without_provenance(1));
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(procedure),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: w!("NovaGlance.Setup"),
        };
        RegisterClassW(&class);
        let mut pointer: POINT = zeroed();
        GetCursorPos(&mut pointer);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let area = monitor.rcWork;
        let window = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.lpszClassName,
            wide("NovaGlance").as_ptr(),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            area.left,
            area.top,
            100,
            100,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return;
        }
        let scale = scale_of(window);
        let (width, height) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        let left = (area.left + area.right - width) / 2;
        let top = (area.top + area.bottom - height) / 2;
        SetWindowPos(window, null_mut(), left, top, width, height, SWP_NOZORDER);
        let corners = DWMWCP_ROUND;
        let dark = paint::scheme().dark as i32;
        for (attribute, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, &raw const corners),
            (DWMWA_USE_IMMERSIVE_DARK_MODE, &raw const dark),
        ] {
            DwmSetWindowAttribute(window, attribute as u32, value.cast(), 4);
        }
        SetTimer(window, 1, 15, None);
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
        let mut message = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PAGES: [Page; 8] = [
        Page::Language,
        Page::Headset,
        Page::Options,
        Page::Working,
        Page::Done,
        Page::Failed,
        Page::AskRemove,
        Page::Removed,
    ];

    fn wizard(page: Page) -> Wizard {
        let mut w = Wizard::new(Place::standard(), false);
        w.entry = Motion::still(1.0);
        w.progress = Motion::still(0.6);
        w.page = page;
        w.animated = false;
        w
    }

    #[test]
    fn every_page_fits_in_every_language() {
        let mut tight = Vec::new();
        let mut headset = None;
        for (index, language) in lang::ALL.iter().enumerate() {
            for page in PAGES {
                let mut w = wizard(page);
                w.headset = headset.take();
                w.language = index;
                lang::choose(index);
                let mut p = Picture::new(WIDTH as i32, HEIGHT as i32, 1.0).unwrap();
                draw(&mut p, &paint::DARK, &mut w, 0);
                headset = w.headset;
                for (text, share) in paint::tests::tight(0.8) {
                    tight.push(format!("{} {share:.2} {text}", language.tag));
                }
            }
        }
        lang::choose(0);
        tight.dedup();
        assert!(tight.is_empty(), "too long:\n{}", tight.join("\n"));
    }

    #[test]
    fn the_whole_way_with_the_keyboard() {
        let mut w = wizard(Page::Language);
        assert!(w.startup && !w.desktop);
        assert!(!w.key(VK_RETURN, false));
        assert_eq!(w.page, Page::Headset);
        assert_eq!(MODELS[w.model].0, "Arctis Nova 5");
        w.key(VK_RETURN, false);
        assert_eq!(w.page, Page::Options);
        // The first press goes to the first option.
        w.key(VK_TAB, false);
        w.key(VK_SPACE, false);
        w.key(VK_TAB, false);
        w.key(VK_SPACE, false);
        assert!(!w.startup && w.desktop);
        w.key(VK_TAB, false);
        w.key(VK_SPACE, false);
        assert_eq!(w.page, Page::Headset);
        assert!(w.key(VK_ESCAPE, false));
        w.page = Page::Working;
        assert!(!w.key(VK_ESCAPE, false), "never closes half-way");
    }

    #[test]
    #[ignore = "writes pictures to look at"]
    fn pictures() {
        let folder = std::env::var("PICTURES").unwrap();
        for tag in std::env::var("LANGS").unwrap().split(',') {
            for (i, page) in PAGES.into_iter().enumerate() {
                let mut w = wizard(page);
                w.language = lang::find(tag);
                lang::choose(w.language);
                let mut p = Picture::new(WIDTH as i32, HEIGHT as i32, 1.0).unwrap();
                let scheme = [&paint::DARK, &paint::LIGHT][(tag == "de") as usize];
                draw(&mut p, scheme, &mut w, 0);
                let canvas = p.canvas();
                let mut file = std::fs::File::create(format!("{folder}/w{tag}-{i}.raw")).unwrap();
                let mut bytes = Vec::new();
                bytes.extend((WIDTH as u32).to_le_bytes());
                bytes.extend((HEIGHT as u32).to_le_bytes());
                bytes.extend(canvas.pixels.iter().flat_map(|p| p.to_le_bytes()));
                file.write_all(&bytes).unwrap();
            }
        }
    }
}
