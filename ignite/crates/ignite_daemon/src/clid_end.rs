//! What follows a turn's end: the facts around it are gathered, `decide` chooses an
//! [`Action`], and the action is carried out.
//!
//! The end is applied once. The turn's row is marked `ended` in the same transaction that
//! gives the slot its next state, and a turn already marked `ended` is never looked at again.
//! Releasing a ticket happens before that transaction: if the daemon dies between the two, the
//! next look finds the turn still unended, the ticket no longer held, and frees the slot.
//! Resuming records the slot as backing off with no pause and the next prompt, then starts the
//! next turn at once, so a daemon that dies between the two starts it on its next look.
//!
//! What each action does to the slot:
//!
//! - `Free`: the slot is free and its session leaves the pool. The ticket and transcript stay
//!   on the row, so the next ticket of the same `lane:` chain can resume the transcript, and
//!   go into `cli_landed`, so a regression the ticket caused can resume it (see `claim`).
//! - `Release`: the ticket is given back through [`crate::dispatchd::Host::release`] with the
//!   note, then as `Free`.
//! - `Resume`: the next turn starts now with the prompt.
//! - `WaitForVerb`: the slot waits until no `ignite` verb of the session runs.
//! - `BackOff`: the slot starts its next turn at the time given.
//! - `Hold`: the app goes on a CLI hold through [`super::Effects::hold`] and the slot is parked
//!   with its ticket held.
//! - `Park`: the slot is parked with its ticket held, and the report goes to
//!   [`super::Effects::report`].
//!
//! [`UNKNOWN_HOLD_ENDS`] ends in a row that the app's adapter cannot place, within
//! [`UNKNOWN_HOLD_WINDOW_S`], skip `decide` and put the app on a CLI hold, as `Hold` does. Such an
//! end parks only its own slot, so a CLI that fails with wording no adapter knows (a new
//! sign-in error, say) would otherwise keep being offered work that fails within seconds. The
//! hold drops the app's stored probe pass, so no slot is offered until a probe turn passes.
//!
//! A failed first turn on a culprit's transcript normally skips `decide` and starts fresh with
//! its fallback prompt. A provider that ran out of API credits cannot start a fresh turn and
//! the ticket is handed back after its verbs finish.

use ignite_core::cli::{
    Action, Facts, HoldReason, PreviousAnswer, SlotState, TurnEnd, TurnEvents, Verb,
};
use ignite_core::ids::{Handle, SessionId};
use ignite_core::protocol::hub::ReleaseCause;
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};
use ignite_store::local::rows::{CliSlot, CliTurn};
use ignite_store::local::{cli_slots as store, cli_verb_results};

use super::{CliDaemon, CliPool, lock, slot_of};

/// How many turns of one app in a row, with no other end between them, must end
/// [`TurnEnd::Unknown`] to put the app on a CLI hold. One such end can be the session's own;
/// three on a machine whose app runs up to three slots point at the app.
pub const UNKNOWN_HOLD_ENDS: usize = 3;

/// How long before the latest of those ends the earliest may have come, in seconds. A machine
/// whose sign-in expired was handed a ticket about every half hour, each failing within
/// seconds, so a 30-minute window could miss it; the ends must also come in a row.
pub const UNKNOWN_HOLD_WINDOW_S: f64 = 2.0 * 3600.0;

impl CliDaemon {
    /// Handles the end of the slot's turn: `forced` is the end when the daemon knows it (an
    /// interrupted or hung turn); otherwise the app classifies the events and `exit`. When the
    /// turn was ended from outside (for example by `ignite tell --now`), any non-clean
    /// classification becomes `TurnEnd::Interrupted` so a provider that prints a failed result
    /// event on `SIGTERM` still resumes with the waiting message instead of parking.
    pub(super) fn finish(
        &self,
        row: &CliSlot,
        turn: &CliTurn,
        events: &TurnEvents,
        exit: Option<i32>,
        ended_from_outside: bool,
        forced: Option<TurnEnd>,
    ) -> Result<()> {
        if row.ticket.is_some()
            && let (Some(session), Ok(number)) = (slot_of(row).session, u32::try_from(turn.turn))
        {
            self.turns.record_worker_memory(&session, number);
        }
        let ended = slot_of(row);
        let cut = match (&ended.session, u32::try_from(turn.turn)) {
            (Some(session), Ok(number))
                if super::lock(&self.cut).remove(&(session.clone(), number)) =>
            {
                self.send_cut_note(session, ended.ticket.as_ref(), number);
                true
            }
            _ => false,
        };
        let app = self.app(&row.app)?.app.clone();
        let end = forced.unwrap_or_else(|| {
            let classified = app.classify(events, exit);
            if (cut || ended_from_outside) && classified != TurnEnd::Clean {
                TurnEnd::Interrupted
            } else {
                classified
            }
        });
        let repeated = self.unknown_in_row(&row.app, &end);
        let mut slot = slot_of(row);
        // The turn was recorded before launching the process. A rollout can be written
        // before the supervisor returns and the slot is marked running.
        slot.since = turn
            .started_at
            .as_deref()
            .and_then(|at| Timestamp::parse(at).ok())
            .or(slot.since);
        let credit_failure = matches!(
            end,
            TurnEnd::Hold {
                reason: HoldReason::InsufficientCredits,
                ..
            }
        );
        if let Some(fallback) = &row.fallback_prompt
            && end != TurnEnd::Clean
            && !credit_failure
            && repeated.is_none()
        {
            self.effects.ended(&slot, &end, events);
            let now = self.now().to_string();
            let note = "Started fresh: the resumed first turn did not finish cleanly";
            let next = self.close(row, turn, &end, exit, SlotState::BackingOff, |r| {
                r.transcript = None;
                r.next_prompt = Some(fallback.clone());
                r.resume_at = Some(now);
                r.handoff_note = Some(note.to_owned());
            })?;
            self.effects.handoff(&slot, note, false);
            return self.start_next(&next);
        }
        let facts = self.facts(row, turn, &end, events)?;
        if credit_failure && (facts.ending_ticket || !facts.running_verbs.is_empty()) {
            return Ok(());
        }
        let action = match repeated {
            // A probe turn ends the hold once the app works again, as after an API error.
            Some(message) => Action::Hold {
                reason: HoldReason::ApiError,
                message,
            },
            None => (self.rules.decide)(&slot_of(row), &end, &facts),
        };
        self.effects.ended(&slot, &end, events);
        self.apply(row, turn, &end, exit, &facts, &action, events)
    }

    /// Counts `end` among `app`'s ends that could not be placed, and returns the hold's message
    /// when it is the [`UNKNOWN_HOLD_ENDS`]th in a row within [`UNKNOWN_HOLD_WINDOW_S`]. An
    /// interrupted end says nothing about the app and leaves the count alone; any other end
    /// shows the app answering and starts it again.
    fn unknown_in_row(&self, app: &str, end: &TurnEnd) -> Option<String> {
        let mut ends = lock(&self.unknown_ends);
        let why = match end {
            TurnEnd::Unknown { why } => why,
            TurnEnd::Interrupted => return None,
            _ => {
                ends.remove(app);
                return None;
            }
        };
        let now = self.now();
        let times = ends.entry(app.to_owned()).or_default();
        times.retain(|at| now.seconds_since(*at) < UNKNOWN_HOLD_WINDOW_S);
        times.push(now);
        if times.len() < UNKNOWN_HOLD_ENDS {
            return None;
        }
        times.clear();
        Some(format!(
            "{UNKNOWN_HOLD_ENDS} turns in a row ended in a way Ignite cannot place, the last \
             with: {why}"
        ))
    }

    /// What `decide` needs besides the slot and the end.
    fn facts(
        &self,
        row: &CliSlot,
        turn: &CliTurn,
        end: &TurnEnd,
        events: &TurnEvents,
    ) -> Result<Facts> {
        let slot = slot_of(row);
        let session = slot
            .session
            .clone()
            .ok_or_else(|| Error::Invalid(format!("slot {} has no session", row.slot)))?;
        let ticket_held = slot
            .ticket
            .as_ref()
            .is_some_and(|ticket| self.host.holders().get(&session) == Some(ticket));
        let waiting = self.database(|conn| store::undelivered(conn, session.as_str()))?;
        // `ignite tell --now` ends the running turn on purpose, so that end says nothing about
        // whether the worker is stuck.
        let cut_for_message = waiting.iter().any(|m| m.urgent != 0);
        let messages = waiting.into_iter().map(|m| m.text).collect();
        let interrupted_in_row = if *end == TurnEnd::Interrupted {
            // An `ignite` command run during the turn shows the worker was making progress,
            // so the count starts again with this end.
            let started = turn
                .started_at
                .as_deref()
                .and_then(|t| Timestamp::parse(t).ok());
            let ran_since = match (self.host.quiet_since(&session), started) {
                (Some(quiet), Some(started)) => quiet > started,
                _ => false,
            };
            if ran_since || cut_for_message {
                1
            } else {
                u32::try_from(row.interrupted_in_row).unwrap_or(0) + 1
            }
        } else {
            0
        };
        let previous = if row.block_sent != 0 {
            PreviousAnswer::BlockSent
        } else if row.backed_off != 0 {
            PreviousAnswer::BackedOff
        } else {
            PreviousAnswer::Other
        };
        let mut running_verbs = self.verbs_of(&session);
        let mut completed_verbs = Vec::new();
        if ticket_held && *end == TurnEnd::Clean {
            // A verb can finish before its activity is removed. Read the handoffs after the
            // live snapshot so a verb that disappears before the snapshot still counts.
            running_verbs.retain(|verb| {
                verb.handle
                    .as_ref()
                    .is_none_or(|handle| !self.host.verb_finished(handle))
            });
            let results = self
                .database(|conn| cli_verb_results::completed(conn, session.as_str(), turn.turn))?;
            completed_verbs.extend(results.into_iter().filter_map(|(id, command)| {
                let handle = Some(Handle::new(id).ok()?);
                (!running_verbs.iter().any(|verb| verb.handle == handle))
                    .then_some(Verb { command, handle })
            }));
        }
        Ok(Facts {
            now: self.now(),
            ticket_held,
            running_verbs,
            completed_verbs,
            ending_ticket: self.host.ending_ticket(&session),
            messages,
            interrupted_in_row,
            previous,
            hold: self.held(&row.app),
            last_text: events.last_text.clone(),
        })
    }

    /// Carries out what `decide` chose after the slot's turn ended.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply(
        &self,
        row: &CliSlot,
        turn: &CliTurn,
        end: &TurnEnd,
        exit: Option<i32>,
        facts: &Facts,
        action: &Action,
        events: &TurnEvents,
    ) -> Result<()> {
        let slot = slot_of(row);
        let interrupted = if *end == TurnEnd::Interrupted {
            i64::from(facts.interrupted_in_row)
        } else {
            0
        };
        let block_sent = *end == TurnEnd::Clean
            && matches!(action, Action::Resume { .. })
            && facts.messages.is_empty()
            && facts.running_verbs.is_empty()
            && facts.completed_verbs.is_empty();
        let backed_off = matches!(action, Action::BackOff { .. });
        let counters = |r: &mut CliSlot| {
            r.interrupted_in_row = interrupted;
            r.block_sent = i64::from(block_sent);
            r.backed_off = i64::from(backed_off);
        };
        match action {
            Action::Free => {
                self.record_landed(row)?;
                self.close(row, turn, end, exit, SlotState::Free, |_| {})?;
            }
            Action::Release { note } => {
                if let (Some(session), Some(ticket)) = (&slot.session, &slot.ticket) {
                    let cause = match end {
                        TurnEnd::PlanLimit { .. } => ReleaseCause::PlanLimit,
                        TurnEnd::Hold { .. } => ReleaseCause::CliHold,
                        _ => ReleaseCause::TakenBack,
                    };
                    self.host.release(session, ticket, note, cause)?;
                }
                self.close(row, turn, end, exit, SlotState::Free, |_| {})?;
            }
            Action::Resume { prompt } => {
                let now = self.now().to_string();
                let next = self.close(row, turn, end, exit, SlotState::BackingOff, |r| {
                    counters(r);
                    r.next_prompt = Some(prompt.clone());
                    r.resume_at = Some(now);
                })?;
                self.start_next(&next)?;
            }
            Action::WaitForVerb { handle, prompt } => {
                self.close(row, turn, end, exit, SlotState::WaitingVerb, |r| {
                    counters(r);
                    r.next_prompt = Some(prompt.clone());
                    r.wait_handle = handle.as_ref().map(ToString::to_string);
                })?;
            }
            Action::BackOff { at, prompt } => {
                self.close(row, turn, end, exit, SlotState::BackingOff, |r| {
                    counters(r);
                    r.next_prompt = Some(prompt.clone());
                    r.resume_at = Some(at.to_string());
                })?;
            }
            Action::Hold { reason, message } => {
                self.effects
                    .hold(&row.app, *reason, message, events.cli_version.as_deref());
                self.close(row, turn, end, exit, SlotState::Parked, |r| {
                    counters(r);
                    r.park_reason = Some(format!("CLI hold ({}): {message}", reason.as_str()));
                })?;
            }
            Action::Park { report } => {
                self.effects.report(&slot, report);
                self.close(row, turn, end, exit, SlotState::Parked, |r| {
                    counters(r);
                    r.park_reason = Some(report.clone());
                })?;
            }
        }
        Ok(())
    }

    /// Marks the turn ended as `end` and gives the slot `state`, changed by `change`, in one
    /// transaction. A slot made free also loses its session, which leaves the pool. Returns
    /// the slot's new row.
    pub(super) fn close(
        &self,
        row: &CliSlot,
        turn: &CliTurn,
        end: &TurnEnd,
        exit: Option<i32>,
        state: SlotState,
        change: impl FnOnce(&mut CliSlot),
    ) -> Result<CliSlot> {
        let now = self.now().to_string();
        let mut turn = turn.clone();
        "ended".clone_into(&mut turn.state);
        turn.ended_at = Some(now.clone());
        turn.exit = exit.map(i64::from);
        turn.end_kind = serde_json::to_string(end).ok();
        let mut next = row.clone();
        state.as_str().clone_into(&mut next.state);
        next.since = Some(now);
        next.next_prompt = None;
        next.wait_handle = None;
        next.resume_at = None;
        next.park_reason = None;
        // Only a slot's first turn after a resume falls back to a new transcript.
        next.fallback_prompt = None;
        change(&mut next);
        // A turn that printed no line never showed its prompt to the worker, so the messages
        // it carried wait for the next turn again. A slot made free has no next turn.
        let requeue = turn.lines_applied == 0 && state != SlotState::Free;
        self.database(|conn| {
            let transaction = conn.transaction()?;
            store::update_turn(&transaction, &turn)?;
            if state != SlotState::WaitingVerb
                && (state != SlotState::BackingOff || *end != TurnEnd::Clean)
            {
                cli_verb_results::end_turn(&transaction, &turn.session, turn.turn)?;
            }
            if requeue {
                store::requeue_messages(&transaction, &turn.session, turn.turn)?;
            }
            // The slot's row is keyed by app and number, so it is written only while it still
            // holds this session.
            let current = store::by_session(&transaction, &turn.session)?;
            if current.is_some_and(|current| current.turn == turn.turn) {
                if state == SlotState::Free {
                    store::remove(&transaction, &turn.session)?;
                    ignite_store::local::pool::remove(&transaction, &turn.session)?;
                } else {
                    store::put(&transaction, &next)?;
                }
            }
            transaction.commit()?;
            Ok(())
        })?;
        Ok(next)
    }

    /// Frees a parked slot whose session no longer holds its ticket: someone released it or
    /// its lease expired. Nothing else looks at such a slot, since only a CLI hold's end
    /// resumes parked slots, so a slot parked for an end `decide` could not place would
    /// otherwise stay taken for good.
    ///
    /// A slot parked by a CLI hold gets its claim checked at the hub when the hold ends.
    /// A slot with no ticket and an unrecognized slot state are left alone.
    pub(super) fn free_if_released(&self, row: &CliSlot) -> Result<()> {
        if row.state != SlotState::Parked.as_str()
            || super::health::parked_by_hold(row.park_reason.as_deref())
        {
            return Ok(());
        }
        let slot = slot_of(row);
        let (Some(session), Some(ticket)) = (&slot.session, &slot.ticket) else {
            return Ok(());
        };
        if self.host.holders().get(session) == Some(ticket) {
            return Ok(());
        }
        self.retire_slot(row, session)
    }

    /// Frees the slot and removes its pool member if the row is still in the state we checked.
    /// The health loop can move a parked slot to backing off while we check its claim.
    pub(super) fn retire_slot(&self, row: &CliSlot, session: &SessionId) -> Result<()> {
        self.database(|conn| {
            let transaction = conn.transaction()?;
            let current = store::by_session(&transaction, session.as_str())?;
            if current.is_some_and(|c| c.state == row.state && c.turn == row.turn) {
                store::remove(&transaction, session.as_str())?;
                ignite_store::local::pool::remove(&transaction, session.as_str())?;
            }
            transaction.commit()?;
            Ok(())
        })
    }
}
