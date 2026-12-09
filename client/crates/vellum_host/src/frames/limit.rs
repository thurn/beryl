//! The FPS Limit setting in the frame loop: the ceiling it puts on the rate rule
//! (`crate::rate`), read when the loop starts and carried out at once when the player changes
//! it during play.

use app_client::settings::FpsLimit;

use super::{FrameLoop, Ticks};
use crate::rate::Step;

/// The highest rate, in frames a second, that `limit` allows. Display allows any rate the
/// display has.
pub(super) fn ceiling(limit: FpsLimit) -> f32 {
    match limit {
        FpsLimit::Display => f32::INFINITY,
        FpsLimit::Sixty => 60.0,
        FpsLimit::Thirty => 30.0,
    }
}

impl<T: Ticks> FrameLoop<T> {
    /// Carries out a change of the FPS Limit setting during play: the rule takes the new
    /// ceiling, and a rate it changes to goes to the ticks at once, so the display link asks
    /// the display for it on the next frame.
    pub(super) fn set_fps_limit(&mut self, limit: FpsLimit) {
        self.fps_limit = limit;
        let Some(rule) = &mut self.rate else {
            return;
        };
        if let Some(Step::Rate(hz)) = rule.set_limit(ceiling(limit)) {
            let previous = self.hz;
            self.hz = hz;
            self.ticks.set_rate(hz);
            // Not the rule's own step, so it carries no measurements.
            self.note_change(previous, self.client.tier(), None);
        }
    }
}
