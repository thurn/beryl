//! Error counting and `error` telemetry events (`save_failed`, `resume_failed`,
//! `save_moved_aside`, `image_failed`, `stall`, `host_replace_failed`).

use std::sync::{Arc, Mutex, PoisonError};

use vellum_session::protocol::Stall;
use vellum_telemetry::Event;

/// The kinds of `error` event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A write of the player's data failed.
    SaveFailed,
    /// A saved game could not be restored.
    ResumeFailed,
    /// A saved game that could not be restored was moved aside.
    SaveMovedAside,
    /// Card images failed to download.
    ImageFailed,
    /// A game ended stalled.
    Stall,
    /// Installing a newer desktop host failed, leaving the old one in place.
    HostReplaceFailed,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Self; 6] = [
        Self::SaveFailed,
        Self::ResumeFailed,
        Self::SaveMovedAside,
        Self::ImageFailed,
        Self::Stall,
        Self::HostReplaceFailed,
    ];

    /// The `kind` the event carries.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::SaveFailed => "save_failed",
            Self::ResumeFailed => "resume_failed",
            Self::SaveMovedAside => "save_moved_aside",
            Self::ImageFailed => "image_failed",
            Self::Stall => "stall",
            Self::HostReplaceFailed => "host_replace_failed",
        }
    }

    pub(super) fn index(self) -> usize {
        Self::ALL.iter().position(|&kind| kind == self).unwrap_or(0)
    }
}

/// How many times each kind of error happened in the run, which `game_finished` reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ErrorCounts(pub(super) [u32; Kind::ALL.len()]);

impl ErrorCounts {
    /// How many times `kind` happened.
    #[must_use]
    pub fn get(&self, kind: Kind) -> u32 {
        self.0[kind.index()]
    }
}

/// The code a failed write of `kind` (the kinds of `journal::write_failed`) sends: replay 1,
/// ledger 2, deck 3, table 4, bug 5, settings 6, and 0 for any other.
#[must_use]
pub fn write_code(kind: &str) -> u8 {
    match kind {
        "replay" => 1,
        "ledger" => 2,
        "deck" => 3,
        "table" => 4,
        "bug" => 5,
        "settings" => 6,
        _ => 0,
    }
}

/// The codes of failed writes that the feed has not yet seen. A write fails on whatever thread
/// writes, so the journal's hook leaves the code here and the feed sends the event.
#[derive(Clone, Default)]
pub(super) struct Writes(pub(super) Arc<Mutex<Vec<u8>>>);

/// The writes of the run that [`super::Hooks::start`] began, which [`write_failed`] adds to.
pub(super) static WRITES: Mutex<Option<Writes>> = Mutex::new(None);

/// Tells the run's telemetry that a write of `kind` failed. The app's write failure hook calls
/// it; it does nothing when the run has no telemetry.
pub fn write_failed(kind: &str) {
    let writes = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(writes) = writes.as_ref() {
        writes
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(write_code(kind));
    }
}

/// What the run has seen of errors: the count and whether the event was sent, for each kind.
#[derive(Default)]
pub(super) struct Errors {
    pub(super) counts: ErrorCounts,
    pub(super) sent: [bool; Kind::ALL.len()],
}

impl super::Hooks {
    /// The updater failed to install a newer desktop host `times` more times: sends
    /// `host_replace_failed` once per run, since the next poll tries again and may fail the same
    /// way.
    pub fn host_replace_failed(&mut self, times: u32) {
        if times > 0 {
            self.note(Kind::HostReplaceFailed, 1, times);
        }
    }

    /// Sends the events for writes that failed since the last call.
    pub(super) fn send_write_failures(&mut self) {
        let codes =
            std::mem::take(&mut *self.writes.0.lock().unwrap_or_else(PoisonError::into_inner));
        for code in codes {
            self.note(Kind::SaveFailed, code, 1);
        }
    }

    /// Counts `times` occurrences of `kind` and sends its event if this run has not yet.
    pub(super) fn note(&mut self, kind: Kind, code: u8, times: u32) {
        let index = kind.index();
        let count = &mut self.errors.counts.0[index];
        *count = count.saturating_add(times);
        let game_count = &mut self.game_errors.0[index];
        *game_count = game_count.saturating_add(times);
        if std::mem::replace(&mut self.errors.sent[index], true) {
            return;
        }
        if let Some(telemetry) = &self.telemetry {
            telemetry.record(&Event::Error {
                kind: kind.name().to_owned(),
                code: code.to_string(),
            });
        }
    }
}

/// The code a stall's `error` event carries.
pub(super) fn stall_code(reason: Stall) -> u8 {
    match reason {
        Stall::DecisionsPerTurn => 1,
        Stall::Turns => 2,
        Stall::StateBasedIterations => 3,
        Stall::Capacity => 4,
    }
}
