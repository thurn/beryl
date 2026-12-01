//! A reversible fade for effects that can turn on or off.

/// A reversible fade, recording when its target last changed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fade {
    /// Whether the fade is rising.
    pub on: bool,
    /// The time when its target last changed.
    pub since: u64,
    from: f32,
}

impl Fade {
    /// How strong the glow is at `now`, given its fade times in nanoseconds.
    #[expect(
        clippy::cast_precision_loss,
        reason = "an age in nanoseconds; a second fits an f32's precision well enough"
    )]
    pub fn level(self, now: u64, (fade_in, fade_out): (f32, f32)) -> f32 {
        let age = now.saturating_sub(self.since) as f32;
        if self.on {
            (self.from + age / fade_in).min(1.0)
        } else {
            (self.from - age / fade_out).max(0.0)
        }
    }

    /// The fade after this frame, when the glow is `wanted` at `now`.
    #[must_use]
    pub fn update(self, wanted: bool, now: u64, times: (f32, f32)) -> Self {
        if wanted == self.on {
            return self;
        }
        Self {
            on: wanted,
            since: now,
            from: self.level(now, times),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMES: (f32, f32) = (100.0, 200.0);

    #[test]
    fn a_fade_comes_up_goes_and_turns_back_from_where_it_stood() {
        let fade = Fade::default().update(true, 1000, TIMES);
        assert!((fade.level(1050, TIMES) - 0.5).abs() < 1e-6);
        assert!((fade.level(1200, TIMES) - 1.0).abs() < 1e-6);
        // Turned off half way up, it goes from one half down to nothing.
        let off = fade.update(false, 1050, TIMES);
        assert!((off.level(1050, TIMES) - 0.5).abs() < 1e-6);
        assert!((off.level(1100, TIMES) - 0.25).abs() < 1e-6);
        assert!(off.level(1200, TIMES).abs() < 1e-6);
        // Wanted again in the same state, it is unchanged.
        assert_eq!(off.update(false, 5000, TIMES), off);
    }
}
