//! The platform's ticks as the frame loop sees them on iOS and Android.

use crate::frames::Ticks;

/// The platform's ticks: the Swift or Kotlin app's display link or frame callback. The app
/// asks its display for the rate stored here, which it reads from each frame's wake, and pauses
/// its ticks when the wake says no frame is wanted.
#[derive(Debug)]
pub struct Platform {
    hz: f32,
}

impl Platform {
    /// The rate the frame loop last asked for.
    #[must_use]
    pub fn hz(&self) -> f32 {
        self.hz
    }
}

impl Default for Platform {
    fn default() -> Self {
        Self { hz: 60.0 }
    }
}

impl Ticks for Platform {
    fn set_running(&mut self, _running: bool) {}

    fn set_rate(&mut self, hz: f32) {
        self.hz = hz;
    }
}
