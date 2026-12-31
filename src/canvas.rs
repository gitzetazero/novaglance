//! Smooth rounded shapes on a plain pixel buffer. Colours are 0xRRGGBB.

pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn scaled(self, by: f32) -> Self {
        Rect::new(self.x * by, self.y * by, self.w * by, self.h * by)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// How much of the pixel at (px, py) a rounded version of this covers.
    pub fn coverage(self, radius: f32, px: usize, py: usize) -> f32 {
        let radius = radius.min(self.w / 2.0).min(self.h / 2.0);
        let dx = abs(px as f32 + 0.5 - self.x - self.w / 2.0) - self.w / 2.0 + radius;
        let dy = abs(py as f32 + 0.5 - self.y - self.h / 2.0) - self.h / 2.0 + radius;
        let outside = sqrt(dx.max(0.0) * dx.max(0.0) + dy.max(0.0) * dy.max(0.0));
        let distance = outside + dx.max(dy).min(0.0) - radius;
        (0.5 - distance).clamp(0.0, 1.0)
    }
}

fn abs(v: f32) -> f32 {
    v.max(-v)
}

/// `f32::sqrt` lives in the standard library, which this program leaves out.
#[cfg(target_arch = "x86_64")]
pub fn sqrt(v: f32) -> f32 {
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
    // SAFETY: SSE is part of every x86-64 processor.
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(v))) }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn sqrt(v: f32) -> f32 {
    v.sqrt()
}

pub fn mix(below: u32, above: u32, amount: f32) -> u32 {
    let a = (amount.clamp(0.0, 1.0) * 256.0) as u32;
    let channel = |shift: u32| {
        let (b, t) = ((below >> shift) & 255, (above >> shift) & 255);
        ((b * (256 - a) + t * a) >> 8) << shift
    };
    channel(16) | channel(8) | channel(0)
}

impl Canvas<'_> {
    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn rounded(&mut self, rect: Rect, radius: f32, color: u32) {
        let height = self.pixels.len() / self.width;
        let (left, right) = span(rect.x, rect.w, self.width);
        let (top, bottom) = span(rect.y, rect.h, height);
        let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0);
        for y in top..bottom {
            // Most of a row is solid; only its ends need the exact maths.
            let from_edge = (y as f32 - rect.y).min(rect.y + rect.h - y as f32 - 1.0);
            let inset = if from_edge >= radius { 0.0 } else { radius };
            let (solid_from, solid_to) = if from_edge >= 0.0 {
                let from = ((rect.x + inset) as usize + 1).clamp(left, right);
                let to = ((rect.x + rect.w - inset) as usize).clamp(from, right);
                (from, to)
            } else {
                (right, right)
            };
            let row = &mut self.pixels[y * self.width..][..self.width];
            row[solid_from..solid_to].fill(color);
            for x in (left..solid_from).chain(solid_to..right) {
                row[x] = mix(row[x], color, rect.coverage(radius, x, y));
            }
        }
    }
}

/// The whole pixels touched by `start..start + size`, kept inside `limit`.
fn span(start: f32, size: f32, limit: usize) -> (usize, usize) {
    // Float to integer casts saturate, so negatives become 0.
    let end = ((start + size) as usize + 1).min(limit);
    ((start as usize).min(end), end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(rect: Rect, radius: f32) -> Vec<u32> {
        let mut pixels = vec![0; 100];
        Canvas {
            pixels: &mut pixels,
            width: 10,
        }
        .rounded(rect, radius, 0xFFFFFF);
        pixels
    }

    #[test]
    fn square_corners_fill_exactly() {
        let p = draw(Rect::new(2.0, 3.0, 4.0, 2.0), 0.0);
        assert_eq!(p.iter().filter(|&&c| c == 0xFFFFFF).count(), 8);
        assert_eq!(p.iter().filter(|&&c| c != 0).count(), 8);
        assert_eq!(p[3 * 10 + 2], 0xFFFFFF);
    }

    #[test]
    fn round_corners_are_empty_and_smooth() {
        let p = draw(Rect::new(0.0, 0.0, 10.0, 10.0), 5.0);
        assert_eq!(p[0], 0);
        assert_eq!(p[55], 0xFFFFFF);
        assert!(p.iter().any(|&c| c != 0 && c != 0xFFFFFF));
    }

    #[test]
    fn the_shortcut_for_solid_parts_changes_nothing() {
        for (x, y, w, h, radius) in [
            (0.0, 0.0, 10.0, 10.0, 5.0),
            (1.3, 2.6, 7.4, 5.1, 2.2),
            (2.0, 3.0, 4.0, 2.0, 0.0),
            (4.4, 4.4, 0.7, 0.7, 1.0),
            (-3.5, 1.2, 9.0, 30.0, 3.0),
            (0.5, 4.0, 9.0, 3.0, 4.0),
        ] {
            let rect = Rect::new(x, y, w, h);
            for (i, &pixel) in draw(rect, radius).iter().enumerate() {
                let exact = mix(0, 0xFFFFFF, rect.coverage(radius, i % 10, i / 10));
                assert_eq!(pixel, exact, "{rect:?} at {},{}", i % 10, i / 10);
            }
        }
    }

    #[test]
    fn shapes_outside_the_buffer_are_clipped() {
        draw(Rect::new(-5.0, -5.0, 100.0, 100.0), 3.0);
        assert!(
            draw(Rect::new(50.0, 50.0, 5.0, 5.0), 1.0)
                .iter()
                .all(|&c| c == 0)
        );
        assert!(
            draw(Rect::new(-9.0, -9.0, 5.0, 5.0), 1.0)
                .iter()
                .all(|&c| c == 0)
        );
    }

    #[test]
    fn mixing_ends_at_both_colours() {
        assert_eq!(mix(0x102030, 0xA0B0C0, 0.0), 0x102030);
        assert_eq!(mix(0x102030, 0xA0B0C0, 1.0), 0xA0B0C0);
    }
}
