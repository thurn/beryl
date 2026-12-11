//! The soft-lock rule: a run fails when the game cannot go on and the client offers no way
//! on, for `SOFT_LOCK_TICKS` ticks in a row.

use kit_frame::frame::Role;
use vellum_protocol::protocol::Status;

use super::{Target, Tick, Verdict, is_settings};

/// How many ticks in a row the game may be stuck before the run fails: two seconds of the
/// client's clock, longer than any wait for a reply or animation that holds a prompt back.
pub const SOFT_LOCK_TICKS: u32 = 120;

/// How the soft-lock failure begins, whatever stuck the game.
pub const SOFT_LOCK: &str = "soft lock";

/// Counts the ticks in a row on which the game is stuck, and fails the run at
/// `SOFT_LOCK_TICKS`. The game is stuck when the viewer must decide and nothing on screen
/// answers (no enabled control and no pressable card), or when the viewer need not decide and
/// the opponent is not deciding either, so no view will come. A click in flight is not stuck:
/// the session's reply decides what comes next. A click left in flight for as long fails the
/// run too, since the session should have answered it.
#[derive(Debug, Default)]
pub struct SoftLock {
    stuck: u32,
    waiting: u32,
}

impl Verdict for SoftLock {
    fn judge(&mut self, tick: &Tick<'_>) -> Option<String> {
        if tick.waiting {
            self.stuck = 0;
            self.waiting += 1;
            return (self.waiting >= SOFT_LOCK_TICKS).then(|| {
                format!("{SOFT_LOCK}: the session has not replied to a click for {SOFT_LOCK_TICKS} ticks")
            });
        }
        self.waiting = 0;
        if !tick.settled {
            self.stuck = 0;
            return None;
        }
        let stuck = match tick.view.map(|view| &view.status) {
            Some(Status::Deciding { .. }) => (!tick.pressable.iter().any(answers))
                .then_some("a decision is pending and nothing on screen answers it"),
            Some(Status::Thinking) => None,
            _ => Some("no decision is pending and the opponent is not deciding"),
        };
        let Some(stuck) = stuck else {
            self.stuck = 0;
            return None;
        };
        self.stuck += 1;
        (self.stuck >= SOFT_LOCK_TICKS)
            .then(|| format!("{SOFT_LOCK}: {stuck} for {SOFT_LOCK_TICKS} ticks"))
    }
}

/// Whether a press on `target` can answer a decision: a card, or a control other than the
/// stop toggles and the buttons that every screen of the game shows (the settings sheet's and
/// the log's).
pub(super) fn answers(target: &Target) -> bool {
    match target.role {
        Role::Card => true,
        Role::Toggle => false,
        _ => !is_settings(&target.locator) && !target.locator.starts_with("button \"Show log\""),
    }
}
