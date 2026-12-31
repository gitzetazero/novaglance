//! Drawing with Windows: an off-screen picture, text, and the colour scheme.

use core::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};
use windows_sys::w;

use crate::canvas::{Canvas, Rect, mix};
use crate::lang::{self, Language};
use crate::logo::Logo;

/// Material Design 3 colour roles.
pub struct Scheme {
    pub dark: bool,
    pub surface: u32,
    pub container: u32,
    pub on_surface: u32,
    pub on_surface_variant: u32,
    pub track: u32,
    pub primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary_container: u32,
    pub on_secondary_container: u32,
    pub error: u32,
    pub error_container: u32,
    pub on_error_container: u32,
}

pub static LIGHT: Scheme = Scheme {
    dark: false,
    surface: 0xF4FBF9,
    container: 0xE9EFED,
    on_surface: 0x161D1C,
    on_surface_variant: 0x3F4947,
    track: 0xD5DBDA,
    primary: 0x006A66,
    primary_container: 0x9CF1EC,
    on_primary_container: 0x00504D,
    secondary_container: 0xCCE8E6,
    on_secondary_container: 0x324B49,
    error: 0xBA1A1A,
    error_container: 0xFFDAD6,
    on_error_container: 0x93000A,
};

pub static DARK: Scheme = Scheme {
    dark: true,
    surface: 0x0E1514,
    container: 0x1A2120,
    on_surface: 0xDDE4E3,
    on_surface_variant: 0xBEC9C7,
    track: 0x2F3635,
    primary: 0x80D5D0,
    primary_container: 0x00504D,
    on_primary_container: 0x9CF1EC,
    secondary_container: 0x324B49,
    on_secondary_container: 0xCCE8E6,
    error: 0xFFB4AB,
    error_container: 0x93000A,
    on_error_container: 0xFFDAD6,
};

/// Follows the light or dark choice in Windows' settings for apps.
pub fn scheme() -> &'static Scheme {
    if chosen_light(w!("AppsUseLightTheme")) {
        &LIGHT
    } else {
        &DARK
    }
}

/// Windows has a separate choice for the taskbar.
pub fn taskbar_is_light() -> bool {
    chosen_light(w!("SystemUsesLightTheme"))
}

fn chosen_light(setting: *const u16) -> bool {
    let mut light = 1u32;
    let mut size = 4;
    // SAFETY: `light` is 4 bytes, as `size` says, and only a DWORD is accepted.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            setting,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut size,
        );
    }
    light != 0
}

/// Windows wants 0xBBGGRR.
pub fn colorref(rgb: u32) -> u32 {
    rgb.swap_bytes() >> 8
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub struct Font {
    pub size: f32,
    pub weight: u32,
    /// `None` for the language in use.
    pub language: Option<&'static Language>,
}

pub const fn font(size: f32, weight: u32) -> Font {
    Font {
        size,
        weight,
        language: None,
    }
}

/// How far text may shrink to fit.
const SMALLEST: f32 = 0.7;

fn create_font(height: f32, weight: u32, language: &Language) -> HFONT {
    let face = match (language.font, weight) {
        (Some(face), _) => face.as_ptr(),
        (None, 600) => w!("Segoe UI Semibold"),
        (None, _) => w!("Segoe UI"),
    };
    // SAFETY: every face name is zero-terminated.
    unsafe {
        CreateFontW(
            -((height + 0.5) as i32),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            0,
            face,
        )
    }
}

/// A picture with transparency. See `assets/README.md` for the format.
pub struct Photo {
    width: usize,
    height: usize,
    pixels: &'static [u8],
}

impl Photo {
    pub const fn new(data: &'static [u8]) -> Self {
        Photo {
            width: data[0] as usize | (data[1] as usize) << 8,
            height: data[2] as usize | (data[3] as usize) << 8,
            pixels: data.split_at(4).1,
        }
    }
}

/// An off-screen picture. Its memory is returned when it is dropped.
pub struct Picture {
    pub dc: HDC,
    pub bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
    width: usize,
    height: usize,
    scale: f32,
    /// Swaps left and right, for languages written that way.
    pub mirrored: bool,
    /// Moves everything sideways, for pages that slide.
    pub shift: f32,
}

impl Picture {
    pub fn new(width: i32, height: i32, scale: f32) -> Option<Self> {
        // SAFETY: a top-down 32-bit bitmap has exactly width * height u32s,
        // which stay valid until the bitmap is deleted in `drop`.
        unsafe {
            let mut info: BITMAPINFO = core::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..info.bmiHeader
            };
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(
                null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if bitmap.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(null_mut());
            SetBkMode(dc, TRANSPARENT as i32);
            Some(Picture {
                dc,
                bitmap,
                previous: SelectObject(dc, bitmap),
                pixels: pixels.cast(),
                width: width as usize,
                height: height as usize,
                scale,
                mirrored: false,
                shift: 0.0,
            })
        }
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        // SAFETY: see `new`; GdiFlush makes sure Windows has finished drawing.
        let pixels = unsafe {
            GdiFlush();
            core::slice::from_raw_parts_mut(self.pixels, self.width * self.height)
        };
        Canvas {
            pixels,
            width: self.width,
        }
    }

    /// From layout pixels to where it goes in the picture.
    fn place(&self, mut rect: Rect) -> Rect {
        rect.x += self.shift;
        if self.mirrored {
            rect.x = self.width as f32 / self.scale - rect.x - rect.w;
        }
        rect.scaled(self.scale)
    }

    pub fn shape(&mut self, rect: Rect, radius: f32, color: u32) {
        let (rect, radius) = (self.place(rect), radius * self.scale);
        self.canvas().rounded(rect, radius, color);
    }

    pub fn logo(&mut self, left: f32, top: f32, mut logo: Logo) {
        let place = self.place(Rect::new(left, top, logo.size, logo.size));
        logo.size *= self.scale;
        let (left, top) = (place.x as usize, place.y as usize);
        let canvas = self.canvas();
        for y in 0..logo.size as usize {
            for x in 0..logo.size as usize {
                let (color, alpha) = logo.pixel(x, y);
                let at = (top + y) * canvas.width + left + x;
                if let Some(pixel) = canvas.pixels.get_mut(at) {
                    *pixel = mix(*pixel, color, alpha);
                }
            }
        }
    }

    /// Draws a photo as large as fits in `rect`, centred.
    pub fn photo(&mut self, rect: Rect, photo: &Photo, opacity: f32) {
        let r = self.place(rect);
        let (from_w, from_h) = (photo.width as f32, photo.height as f32);
        // Source pixels for each drawn one.
        let step = (from_w / r.w).max(from_h / r.h);
        let (w, h) = ((from_w / step) as usize, (from_h / step) as usize);
        let left = (r.x + (r.w - w as f32) / 2.0).max(0.0) as usize;
        let top = (r.y + (r.h - h as f32) / 2.0).max(0.0) as usize;
        let opacity = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
        let canvas = self.canvas();
        let range = |at: usize, end: usize| {
            let from = ((at as f32 * step) as usize).min(end - 1);
            let to = (((at + 1) as f32 * step) as usize).clamp(from + 1, end);
            from..to
        };
        for y in 0..h {
            let rows = range(y, photo.height);
            for x in 0..w {
                // The average of all source pixels that land here.
                let columns = range(x, photo.width);
                let count = (rows.len() * columns.len()) as u32;
                let mut sum = [0u32; 4];
                for row in rows.clone() {
                    let line = row * photo.width;
                    let part = &photo.pixels[(line + columns.start) * 4..(line + columns.end) * 4];
                    for pixel in part.as_chunks::<4>().0 {
                        for (sum, &value) in sum.iter_mut().zip(pixel) {
                            *sum += value as u32;
                        }
                    }
                }
                if sum[3] == 0 || left + x >= canvas.width {
                    continue;
                }
                let at = (top + y) * canvas.width + left + x;
                if let Some(pixel) = canvas.pixels.get_mut(at) {
                    let [blue, green, red, alpha] = sum.map(|s| s * opacity / count / 256);
                    let under = |shift: u32| (*pixel >> shift & 255) * (255 - alpha) / 255;
                    *pixel = (red + under(16)).min(255) << 16
                        | (green + under(8)).min(255) << 8
                        | (blue + under(0)).min(255);
                }
            }
        }
    }

    /// One vertically centred line, or wrapped lines from the top. Text that
    /// is too long for its place gets smaller, down to a readable limit.
    pub fn text(&self, text: &[u16], rect: Rect, font: Font, align: Align, color: u32, wrap: bool) {
        // Windows reads even a text of length 0, which has no address.
        if text.is_empty() {
            return;
        }
        let r = self.place(rect);
        let language = font.language.unwrap_or(lang::now());
        let align = match (align, self.mirrored) {
            (Align::Left, true) => Align::Right,
            (Align::Right, true) => Align::Left,
            (align, _) => align,
        };
        let mut format = DT_NOPREFIX
            | match align {
                Align::Left => DT_LEFT,
                Align::Center => DT_CENTER,
                Align::Right => DT_RIGHT,
            }
            | if wrap {
                DT_WORDBREAK
            } else {
                DT_SINGLELINE | DT_VCENTER
            };
        if language.rtl {
            format |= DT_RTLREADING;
        }
        let full = font.size * self.scale;
        let mut size = full;
        loop {
            let handle = create_font(size, font.weight, language);
            let mut needed = RECT {
                left: 0,
                top: 0,
                right: r.w as i32,
                bottom: 0,
            };
            let len = text.len() as i32;
            // SAFETY: the text length is passed along, and the font is
            // deselected before it is deleted.
            unsafe {
                let previous = SelectObject(self.dc, handle);
                DrawTextW(
                    self.dc,
                    text.as_ptr(),
                    len,
                    &mut needed,
                    format | DT_CALCRECT,
                );
                let share = if wrap {
                    // Half the way, as larger lines also break earlier.
                    (r.h / needed.bottom.max(1) as f32 + 1.0) / 2.0
                } else {
                    r.w / (needed.right - needed.left).max(1) as f32
                };
                let fits = if wrap {
                    needed.bottom as f32 <= r.h + 1.0 && needed.right as f32 <= r.w + 1.0
                } else {
                    share >= 1.0
                };
                let smallest = full * SMALLEST;
                if fits || size <= smallest {
                    #[cfg(test)]
                    tests::note(text, if fits { size / full } else { 0.0 });
                    let mut bounds = RECT {
                        left: r.x as i32,
                        top: r.y as i32,
                        right: (r.x + r.w) as i32,
                        bottom: (r.y + r.h) as i32,
                    };
                    let end = if fits { DT_NOCLIP } else { DT_END_ELLIPSIS };
                    SetTextColor(self.dc, colorref(color));
                    DrawTextW(self.dc, text.as_ptr(), len, &mut bounds, format | end);
                    SelectObject(self.dc, previous);
                    DeleteObject(handle);
                    return;
                }
                SelectObject(self.dc, previous);
                DeleteObject(handle);
                size = (size * share.min(0.98)).max(smallest);
            }
        }
    }

    /// An icon turned clockwise around the middle of `rect`.
    pub fn turned_icon(&self, icon: u16, rect: Rect, size: f32, degrees: f32, color: u32) {
        // SAFETY: plain functions of the C library that comes with Windows.
        unsafe extern "C" {
            safe fn sinf(x: f32) -> f32;
            safe fn cosf(x: f32) -> f32;
        }
        let r = self.place(rect);
        let height = (size * self.scale + 0.5) as i32;
        let angle = degrees * core::f32::consts::PI / 180.0;
        let (sin, cos) = (sinf(angle), cosf(angle));
        // Windows turns text around its top left corner, so that is moved.
        let half = height as f32 / 2.0;
        let x = r.x + r.w / 2.0 - half * cos + half * sin;
        let y = r.y + r.h / 2.0 - half * sin - half * cos;
        let turn = -(degrees * 10.0) as i32;
        // SAFETY: the font is deselected before it is deleted.
        unsafe {
            let font = CreateFontW(
                -height,
                0,
                turn,
                turn,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                0,
                w!("Segoe MDL2 Assets"),
            );
            let previous = SelectObject(self.dc, font);
            SetTextColor(self.dc, colorref(color));
            TextOutW(self.dc, (x + 0.5) as i32, (y + 0.5) as i32, &icon, 1);
            SelectObject(self.dc, previous);
            DeleteObject(font);
        }
    }

    pub fn show(&self, target: HDC) {
        // SAFETY: both device contexts are valid for the call.
        unsafe {
            BitBlt(
                target,
                0,
                0,
                self.width as i32,
                self.height as i32,
                self.dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: both objects were made in `new` and are not used again.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// Milliseconds, for animations.
pub fn now() -> u64 {
    // SAFETY: no pointers involved.
    unsafe { GetTickCount64() }
}

/// Follows "Animation effects" in Windows' settings.
pub fn animations_wanted() -> bool {
    let mut wanted = 1i32;
    // SAFETY: this query writes one 4-byte value.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut wanted).cast(), 0);
    }
    wanted != 0
}

/// Marks the whole window for repainting.
pub fn repaint(window: windows_sys::Win32::Foundation::HWND) {
    // SAFETY: a null rectangle means the whole window.
    unsafe {
        InvalidateRect(window, null(), 0);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static TIGHT: RefCell<Vec<(String, f32)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn note(text: &[u16], share: f32) {
        let text = String::from_utf16_lossy(text);
        TIGHT.with_borrow_mut(|all| all.push((text, share)));
    }

    /// Texts drawn since the last call that shrank below `limit`, with how
    /// far; 0 means that it did not fit at all.
    pub fn tight(limit: f32) -> Vec<(String, f32)> {
        let all = TIGHT.take();
        all.into_iter()
            .filter(|(_, share)| *share < limit)
            .collect()
    }

    #[test]
    fn no_text_draws_nothing() {
        let mut p = Picture::new(40, 20, 1.0).unwrap();
        p.canvas().clear(0);
        let r = Rect::new(0.0, 0.0, 40.0, 20.0);
        for wrap in [false, true] {
            p.text(&[], r, font(12.0, 400), Align::Left, 0xFFFFFF, wrap);
        }
        assert!(p.canvas().pixels.iter().all(|&pixel| pixel == 0));
    }
}
