//! Values that glide instead of jumping.

/// One moving value. It costs nothing while it stands still.
#[derive(Clone, Copy)]
pub struct Motion {
    from: f32,
    to: f32,
    start: u64,
    ms: u32,
}

impl Motion {
    pub const fn still(at: f32) -> Self {
        Motion {
            from: at,
            to: at,
            start: 0,
            ms: 0,
        }
    }

    /// Heads for a new goal from wherever it is now.
    pub fn aim(&mut self, to: f32, now: u64, ms: u32) {
        if to != self.to {
            *self = Motion {
                from: self.at(now),
                to,
                start: now,
                ms,
            };
        }
    }

    pub fn moving(&self, now: u64) -> bool {
        now.saturating_sub(self.start) < self.ms as u64
    }

    /// Fast at first, then settling, as Material motion does.
    pub fn at(&self, now: u64) -> f32 {
        if !self.moving(now) {
            return self.to;
        }
        let left = 1.0 - now.saturating_sub(self.start) as f32 / self.ms as f32;
        self.to + (self.from - self.to) * left * left * left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glides_to_the_goal_and_stops() {
        let mut m = Motion::still(0.0);
        assert!(!m.moving(0));
        m.aim(10.0, 1_000, 200);
        assert_eq!(m.at(1_000), 0.0);
        let middle = m.at(1_100);
        assert!(middle > 5.0 && middle < 10.0);
        assert!(m.moving(1_199) && !m.moving(1_200));
        assert_eq!(m.at(5_000), 10.0);
    }

    #[test]
    fn a_new_goal_starts_from_the_current_place() {
        let mut m = Motion::still(0.0);
        m.aim(10.0, 0, 200);
        let place = m.at(50);
        m.aim(0.0, 50, 200);
        assert_eq!(m.at(50), place);
        assert_eq!(m.at(250), 0.0);
    }

    #[test]
    fn aiming_at_the_same_goal_does_not_restart() {
        let mut m = Motion::still(0.0);
        m.aim(10.0, 0, 200);
        m.aim(10.0, 150, 200);
        assert!(!m.moving(200));
    }

    #[test]
    fn without_animations_it_jumps() {
        let mut m = Motion::still(0.0);
        m.aim(10.0, 5, 0);
        assert!(!m.moving(5));
        assert_eq!(m.at(5), 10.0);
    }
}
