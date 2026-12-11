//! The soft-lock rules. A run fails when the game cannot go on and the client offers no way
//! on, for `SOFT_LOCK_TICKS` ticks in a row (`SoftLock`). It also fails when one decision of
//! the viewer's outlasts the random policy (`Progress`): after `HAND_OVER_ACTIONS` actions of
//! the policy on the same decision (the same `DecisionId`), the decision goes to a
//! `Completer`, and the run fails if it is still open after `COMPLETER_ACTIONS` completer
//! actions or the completer has no move left. The count starts again whenever the decision's
//! id changes, as it does when an Undo returns to an earlier decision. The navigation policy
//! hands over the same way, since both policies take their actions in the same loop.

use kit_frame::frame::Role;
use vellum_protocol::protocol::{DecisionId, Status};

use super::actions::Action;
use super::complete::{Handing, covered};
use super::{Target, Tick, Verdict, is_settings};

/// How many actions of the random or navigation policy a decision may take before it is
/// handed to a `Completer`.
pub const HAND_OVER_ACTIONS: u32 = 60;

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

/// Counts the policy's actions on the viewer's open decision and hands it to a completer once
/// `HAND_OVER_ACTIONS` have not closed it.
#[derive(Default)]
pub(super) struct Progress {
    decision: Option<DecisionId>,
    actions: u32,
    completer: Option<Handing>,
}

impl Progress {
    /// The completer's action for this tick, if the decision has been handed over, or why the
    /// run fails. None leaves the tick to the policy. The hand-over waits while the settings
    /// sheet or the log covers the prompt, or `closing` says the policy has just opened the
    /// sheet and its frame has not drawn it yet. The policy closes them on its own.
    pub(super) fn act(&mut self, tick: &Tick<'_>, closing: bool) -> Result<Option<Action>, String> {
        let Some(Status::Deciding { decision }) = tick.view.map(|view| &view.status) else {
            return Ok(None);
        };
        if self.decision != Some(decision.id) {
            *self = Self {
                decision: Some(decision.id),
                ..Self::default()
            };
        }
        if self.completer.is_none()
            && self.actions >= HAND_OVER_ACTIONS
            && !closing
            && !covered(tick)
        {
            self.completer = Some(Handing::taking(decision));
        }
        self.completer
            .as_mut()
            .map(|completer| completer.act(tick))
            .transpose()
    }

    /// Counts an action of the policy, which is not a wait, on the decision.
    pub(super) fn took(&mut self, action: &Action) {
        if self.completer.is_none() && *action != Action::Wait {
            self.actions += 1;
        }
    }
}
