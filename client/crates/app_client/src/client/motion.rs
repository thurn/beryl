//! Reduced motion: the Reduce Motion setting and the operating system's own preference, which
//! the host sends as `Input::ReduceMotion` because the client core reads no system state.

use kit_frame::frame::Wake;

use super::Client;
use crate::settings::ReduceMotion;

/// The motion preference the client follows.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Motion {
    /// The operating system's preference as the host last sent it, false before it has.
    system: bool,
    /// Whether frames are drawn with reduced motion now.
    reduced: bool,
}

impl Client {
    /// Takes the operating system's reduced-motion preference from the host.
    pub(super) fn system_motion(&mut self, reduced: bool) {
        self.features.motion.system = reduced;
        self.apply_motion();
    }

    /// Draws with reduced motion when the setting is On, or when it is System and the operating
    /// system prefers it, and redraws when that changed.
    pub(super) fn apply_motion(&mut self) {
        let reduced = match self.settings.reduce_motion {
            ReduceMotion::System => self.features.motion.system,
            ReduceMotion::On => true,
            ReduceMotion::Off => false,
        };
        if reduced != self.features.motion.reduced {
            self.set_reduced_motion(reduced);
        }
    }

    /// Shares the effective preference with frame rendering, script playback and interface motion.
    fn set_reduced_motion(&mut self, enabled: bool) {
        self.features.motion.reduced = enabled;
        self.frame.set_reduced_motion(enabled);
        self.layer.set_reduced_motion(enabled);
        self.show.set_reduced_motion(enabled);
        if enabled {
            self.prepare_scroll(self.now);
        }
        self.wake = Wake::Now;
    }
}
