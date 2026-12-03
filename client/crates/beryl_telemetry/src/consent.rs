//! The player's consent: whether the Analytics prompt has been answered, and the two switches it
//! sets, "Collect crash reports" and "Collect gameplay logs".
//!
//! - Analytics batches and replays are written and sent only while gameplay logs are on.
//! - Crash reports (Sentry envelopes and minidumps) are written before the prompt is answered
//!   and held until it is. They are sent once it is answered with crash reports on, and deleted
//!   when it is answered with them off.
//! - Bug reports are sent on purpose, so no switch governs them.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::spool::Kind;

/// What the player has agreed to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Consent {
    /// Whether the Analytics prompt has been answered.
    pub asked: bool,
    /// "Collect crash reports".
    pub crash_reports: bool,
    /// "Collect gameplay logs".
    pub gameplay_logs: bool,
}

impl Consent {
    /// The prompt answered with "Yes".
    pub const YES: Self = Self {
        asked: true,
        crash_reports: true,
        gameplay_logs: true,
    };
    /// The prompt answered with "No".
    pub const NO: Self = Self {
        asked: true,
        crash_reports: false,
        gameplay_logs: false,
    };

    /// Whether an item of `kind` may be written to the spool.
    #[must_use]
    pub const fn may_write(self, kind: Kind) -> bool {
        match kind {
            Kind::Analytics | Kind::Replay => self.gameplay_logs,
            Kind::Envelope | Kind::Minidump => !self.asked || self.crash_reports,
            Kind::Bundle => true,
        }
    }

    /// Whether an item of `kind` may be sent now. A crash report written before the prompt was
    /// answered may be written but not sent.
    #[must_use]
    pub const fn may_send(self, kind: Kind) -> bool {
        match kind {
            Kind::Analytics | Kind::Replay => self.asked && self.gameplay_logs,
            Kind::Envelope | Kind::Minidump => self.asked && self.crash_reports,
            Kind::Bundle => true,
        }
    }
}

/// Consent as the uploader reads it, live, while the app changes it.
#[derive(Debug, Default)]
pub(crate) struct LiveConsent {
    asked: AtomicBool,
    crash_reports: AtomicBool,
    gameplay_logs: AtomicBool,
}

impl LiveConsent {
    pub(crate) fn new(consent: Consent) -> Self {
        let live = Self::default();
        live.set(consent);
        live
    }

    pub(crate) fn get(&self) -> Consent {
        Consent {
            asked: self.asked.load(Ordering::Acquire),
            crash_reports: self.crash_reports.load(Ordering::Acquire),
            gameplay_logs: self.gameplay_logs.load(Ordering::Acquire),
        }
    }

    pub(crate) fn set(&self, consent: Consent) {
        // The switches before `asked`, so a reader that sees the answer sees its switches.
        self.crash_reports
            .store(consent.crash_reports, Ordering::Release);
        self.gameplay_logs
            .store(consent.gameplay_logs, Ordering::Release);
        self.asked.store(consent.asked, Ordering::Release);
    }
}
