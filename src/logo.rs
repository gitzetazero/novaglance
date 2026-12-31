//! The logo: an Arctis Nova 5 seen from the front, whose ear cups are the
//! battery gauge. Described on a 32 by 32 grid and drawn at any size.

use crate::canvas::{Rect, sqrt};

#[derive(Clone, Copy)]
pub struct Logo {
    /// Width and height in pixels.
    pub size: f32,
    /// `None` while there is no level to show.
    pub battery: Option<f32>,
    /// Width of the ear cups on the grid. Slim ones leave room for a number.
    pub cups: f32,
    /// Headband colour.
    pub frame: u32,
    /// Colour of the filled part of the ear cups.
    pub charge: u32,
    /// Colour of the empty part, drawn faintly.
    pub empty: u32,
}

pub const WIDE: f32 = 8.5;

const CENTER: (f32, f32) = (16.0, 15.5);
const CUP_TOP: f32 = 13.0;
const CUP_BOTTOM: f32 = 30.0;
const EMPTY_ALPHA: f32 = 0.42;

impl Logo {
    /// Colour and opacity (0 to 1) of one pixel.
    pub fn pixel(&self, x: usize, y: usize) -> (u32, f32) {
        let scale = self.size / 32.0;
        let (gx, gy) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
        // Distances are on the grid; this turns them into smooth edges.
        let smooth = |distance: f32| (0.5 - distance * scale).clamp(0.0, 1.0);

        let width = self.cups;
        let in_cup = [0.0, 32.0 - width]
            .map(|left| Rect::new(left, CUP_TOP, width, CUP_BOTTOM - CUP_TOP))
            .map(|cup| cup.scaled(scale).coverage(4.0 * scale, x, y));
        let in_cup = in_cup[0].max(in_cup[1]);
        if in_cup > 0.0 {
            let level = self.battery.unwrap_or(0.0) / 100.0;
            let filled = smooth(CUP_BOTTOM - level * (CUP_BOTTOM - CUP_TOP) - gy);
            let color = if filled >= 0.5 {
                self.charge
            } else {
                self.empty
            };
            return (color, in_cup * (EMPTY_ALPHA + (1.0 - EMPTY_ALPHA) * filled));
        }

        let arc = |radius: f32, thickness: f32| {
            let dx = gx - CENTER.0;
            let dy = (gy - CENTER.1).min(0.0);
            let from_line = sqrt(dx * dx + dy * dy) - radius;
            let edge = from_line.max(-from_line) - thickness / 2.0;
            smooth(edge.max(gy - CUP_TOP - 1.0))
        };
        // The steel band, and the ski-goggle strap that hangs inside it.
        let strap = if self.size >= 28.0 {
            arc(8.8, 1.2) * 0.7
        } else {
            0.0
        };
        (self.frame, arc(12.6, 2.6).max(strap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logo(battery: Option<f32>) -> Logo {
        Logo {
            size: 32.0,
            battery,
            cups: WIDE,
            frame: 1,
            charge: 2,
            empty: 3,
        }
    }

    #[test]
    fn cups_fill_from_the_bottom() {
        let filled = |battery| {
            (0..32)
                .filter(|&y| logo(battery).pixel(4, y).0 == 2)
                .count()
        };
        assert_eq!(filled(None), 0);
        assert_eq!(filled(Some(0.0)), 0);
        assert_eq!(filled(Some(100.0)), 17);
        assert!((8..=9).contains(&filled(Some(50.0))));
    }

    #[test]
    fn corners_and_middle_are_see_through() {
        for (x, y) in [(0, 0), (31, 0), (16, 25), (0, 31)] {
            assert_eq!(logo(Some(50.0)).pixel(x, y).1, 0.0, "at {x},{y}");
        }
        assert_eq!(logo(Some(50.0)).pixel(16, 2).1, 1.0);
    }

    #[test]
    fn both_sides_match() {
        for y in 0..32 {
            for x in 0..16 {
                let (left, right) = (
                    logo(Some(40.0)).pixel(x, y),
                    logo(Some(40.0)).pixel(31 - x, y),
                );
                assert_eq!(left.0, right.0);
                assert!((left.1 - right.1).abs() < 0.01);
            }
        }
    }
}
