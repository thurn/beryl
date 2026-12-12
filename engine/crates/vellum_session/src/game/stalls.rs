//! The stalls a player's game reports. A player's game plays under [`Limits::PLAYER`], which
//! lifts the budgets of decisions per turn and of turns, so a loop the engine would end as a
//! stalled game under the search budgets ([`Limits::DEFAULT`]) goes on instead. Passing one of
//! those budgets is a bug in the engine or a card, or a long but legal turn: the session checks
//! the default budgets itself after each step the engine plays, and the first time the game
//! passes one, it journals the reason and the turn and records them in the replay
//! ([`ReplayFile::stalls`](crate::ReplayFile::stalls)). The game goes on. The budget a player's
//! game keeps, state-based iterations, still ends it as the engine ends it, and is reported the
//! same way.

use serde_json::json;
use vellum_engine::{Large, Limits, Outcome, StallReason, Step};

use crate::journal;
use crate::replay::StallReport;

use super::{Boards, Game, on_board};

/// How many decisions one turn of a player's game may make before the session reports it. It is
/// five times the budget search plays under ([`Limits::DEFAULT`]), because a loop that wins
/// the game, such as the agent casting a creature for free over and over to drain the player
/// one life per lap, legally makes more decisions in one turn than a rollout is allowed, and
/// is no fault. A runaway loop still passes this budget within moments.
const REPORTED_DECISIONS_PER_TURN: u16 = 5 * Limits::DEFAULT.decisions_per_turn;

impl Game {
    /// Each budget this game passed, once each, in the order the session found them: what a
    /// report of the game, such as one sent to telemetry, reads. A game resumed from its replay
    /// keeps the reports of its record.
    pub fn stalls(&self) -> &[StallReport] {
        &self.replay.stalls
    }

    /// Reports each default budget the game has passed with the step the engine just played,
    /// `step`, which it had not reported yet. The engine stalls a game at the decision it would
    /// offer with the budget of decisions used up, and as it would begin the turn after the
    /// budget of turns, so the game has passed a budget once its count is beyond it.
    pub(super) fn check_stalls(&mut self, step: Option<&Step<Large>>) {
        let (decisions, turns, turn) = on_board!(&self.board, b => (
            b.state.budgets().decisions,
            b.state.turns_for_limit(),
            b.state.turn().number(),
        ));
        let limits = Limits::DEFAULT;
        // A combo shortcut's run makes as many decisions as its loop needs, which no player
        // made by hand: the session counts the rest of the turn's.
        let decisions = decisions.saturating_sub(self.combos.excused(turn));
        if !self.combos.running() && decisions > REPORTED_DECISIONS_PER_TURN {
            self.report_stall(StallReason::DecisionsPerTurn, turn);
        }
        if turns > limits.turns {
            self.report_stall(StallReason::Turns, turn);
        }
        if let Some(Step::Over(Outcome::Stalled(reason))) = step {
            self.report_stall(*reason, turn);
        }
    }

    /// Journals and records that the game passed the budget `reason` in turn `turn`, unless it
    /// was reported before.
    fn report_stall(&mut self, reason: StallReason, turn: u16) {
        let reason = reason.into();
        if self.replay.stalls.iter().any(|s| s.reason == reason) {
            return;
        }
        let report = StallReport { reason, turn };
        journal::warn(
            "session",
            "the game passed a budget of the engine",
            json!({ "session": self.session.0, "reason": report.reason, "turn": report.turn }),
        );
        self.replay.stalls.push(report);
    }
}
