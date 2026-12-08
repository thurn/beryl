//! How much detail the event sink keeps for its caller.
//!
//! Implements: none. Selects which events to record.

use super::{Cause, Event, Layout, ObjectRef, Sink};

impl<L: Layout> Sink<L> {
    /// A sink that drops every event.
    pub fn off() -> Self {
        Self::default()
    }

    /// A sink that keeps every event until drained.
    pub fn recording() -> Self {
        Self {
            on: true,
            ..Self::default()
        }
    }

    /// A recording sink that also keeps looks whose cards move together without a pick.
    pub fn recording_with_automatic_looks() -> Self {
        Self {
            automatic_looks: true,
            ..Self::recording()
        }
    }

    #[inline]
    pub(crate) fn records_automatic_looks(&self) -> bool {
        self.automatic_looks
    }

    /// Whether it keeps events: what only a recording sink is told may be left unread
    /// otherwise.
    #[inline]
    pub fn records(&self) -> bool {
        self.on
    }

    /// Records the mana actually spent on a tap ability for a scenario trace.
    pub fn note_mana_tap_payment(&mut self, source: ObjectRef<L>, spent: [u32; 6]) {
        if self.on && spent.iter().any(|&n| n > 0) {
            self.keep(Event::ManaTapPayment { source, spent });
        }
    }

    /// Whether a note would be recorded as the direct effect of a spell or ability on the stack.
    #[inline]
    pub fn records_resolution(&self) -> bool {
        self.records() && matches!(self.scopes.cause(), Cause::Effect { .. })
    }
}
