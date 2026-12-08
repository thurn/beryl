//! Reading a running turn: its `output.log` is read from the start whenever the loop looks,
//! and what each line causes is applied once.
//!
//! - Only whole lines count. A line the CLI is still writing has no newline yet and is read
//!   the next time, so a half-written JSON object is never skipped as "not JSON".
//! - `cli_turns.lines_applied` is how many lines' effects were applied. The effects of the
//!   lines after it are the difference between what the whole text says and what its first
//!   `lines_applied` lines say, so reading the same log twice changes nothing.
//! - The effects are: the transcript ID, model and CLI version on the slot and turn rows, new
//!   usage samples for [`super::Effects::usage`], and the model check.
//! - Model check: a Claude turn's first line names the model before any request is made. One
//!   other than the slot asked for (leaving aside a `[1m]` suffix, the long-context variant)
//!   ends the turn, releases the ticket and hides that model for 10 minutes. `--fallback-model`
//!   is never passed, so a different model means the CLI chose it on its own.
//! - A hung turn is one whose `output.log` has not grown while no `ignite` verb of the session
//!   runs. Silence is timed from the later of the log's last growth and the end of the
//!   session's last `ignite` command, since a CLI whose shell runs a verb in the background
//!   writes nothing until that verb's result reaches it. The limit is [`HANG_S`] when the CLI
//!   program has no live child process, and [`HANG_ANYWAY_S`] whatever its children are or
//!   when they cannot be listed. Its process is ended and its ticket released, as for a worker that stayed idle after a reminder. The
//!   longer limit exists because a CLI can block with its helper processes alive: an `agy`
//!   turn whose provider refused requests for quota wrote nothing for eight hours while its
//!   process lived. A provider's CLI hold does not excuse the silence, and the release frees
//!   the slot instead of parking it with the ticket, so a hold never keeps a hung turn's ticket.
//! - A CLI that reported success should exit promptly. After [`TURN_EXIT_GRACE_S`] without
//!   output or an Ignite verb, the daemon ends its process even if it still has live children.
//!   Claude's CLI stays alive after a result while a background shell command runs, and starts
//!   another model request when that command ends. When the command is an `ignite` verb, the
//!   process is waiting for real work: the grace period starts again when the verb ends, so the
//!   worker reads the verb's result instead of losing its turn to the moment the verb finished.
//! - A terminal API credit failure puts the provider on hold as soon as the result arrives.
//!   The ticket is saved and released once its verbs finish and the CLI exits or uses its grace.

use std::fs;
use std::path::Path;

use ignite_core::cli::{CliApp, HoldReason, SlotState, TurnEnd, TurnEvents};
use ignite_core::ids::SessionId;
use ignite_core::protocol::hub::ReleaseCause;
use ignite_core::traits::{Error, Result};
use ignite_store::local::cli_slots as store;
use ignite_store::local::rows::{CliSlot, CliTurn};

use super::{CliDaemon, CliPool, Recovery, slot_of};

/// Seconds without growth of `output.log` after which a turn with nothing else running is hung.
pub const HANG_S: f64 = 1800.0;
/// Seconds without growth of `output.log` after which a turn with no `ignite` verb running is
/// hung even if the CLI program has live children. A foreground tool call is cut off by the CLI
/// long before this, so a child silent this long is not doing the worker's work.
pub const HANG_ANYWAY_S: f64 = 3600.0;
/// Seconds a CLI has to exit after reporting success or a terminal billing failure and falling quiet.
const TURN_EXIT_GRACE_S: f64 = 60.0;

/// `text` cut after its last newline: the lines the CLI has finished writing.
pub fn whole_lines(text: &str) -> &str {
    text.rfind('\n').map_or("", |end| &text[..=end])
}

/// The first `lines` lines of `text`, each with its newline.
fn first_lines(text: &str, lines: usize) -> &str {
    if lines == 0 {
        return "";
    }
    text.match_indices('\n')
        .nth(lines - 1)
        .map_or(text, |(end, _)| &text[..=end])
}

/// What the whole lines of `text`, a turn's `output.log` as far as it has been written, say.
pub fn read_text(app: &dyn CliApp, text: &str) -> TurnEvents {
    app.read(whole_lines(text))
}

/// What a turn's `output.log` at `output` says so far, read from its start through `app`. A
/// file that cannot be read says nothing yet.
pub fn read_turn(app: &dyn CliApp, output: &Path) -> TurnEvents {
    let text = fs::read_to_string(output).unwrap_or_default();
    read_text(app, &text)
}

/// A model ID without the `[1m]` suffix Claude adds for its long-context variant.
fn base_model(model: &str) -> &str {
    model.strip_suffix("[1m]").unwrap_or(model)
}

/// Whether a turn asked for `asked` and its first line named `started`.
pub fn wrong_model(asked: Option<&str>, started: Option<&str>) -> bool {
    match (asked, started) {
        (Some(asked), Some(started)) => base_model(asked) != base_model(started),
        _ => false,
    }
}

impl CliDaemon {
    /// Reads the slot's running turn, applies its new lines, and handles its end when its run
    /// says it ended, it was interrupted, or it hung.
    pub(super) fn watch(&self, row: &CliSlot) -> Result<()> {
        let slot = slot_of(row);
        let Some(session) = slot.session.clone() else {
            return Ok(());
        };
        let Some(turn) = self.turn_row(&session, slot.turn)? else {
            return Err(Error::NotFound(format!("turn {} of {session}", slot.turn)));
        };
        if turn.state == "ended" {
            return Ok(());
        }
        let app = self.app(&row.app)?.app.clone();
        // The run is asked first, so the text read after it holds every line of an ended turn.
        let recovery = self.turns.recover(&session, slot.turn);
        let text = self.turns.output(&session, slot.turn).unwrap_or_default();
        let events = read_text(app.as_ref(), &text);
        self.send_digest(&row.app, &session, slot.ticket.as_ref(), slot.turn, &text);
        let mut row = row.clone();
        let turn = self.apply_lines(&mut row, turn, app.as_ref(), &text, &events)?;
        let row = &row;
        if wrong_model(row.model.as_deref(), events.model.as_deref()) {
            return self.refuse_model(row, &turn, &events);
        }
        let failure = events.result_error.then(|| app.classify(&events, None));
        if let Some(TurnEnd::Hold {
            reason: HoldReason::InsufficientCredits,
            message,
        }) = &failure
        {
            if self.held(&row.app).is_none() {
                self.effects.hold(
                    &row.app,
                    HoldReason::InsufficientCredits,
                    message,
                    events.cli_version.as_deref(),
                );
            }
            // A supervised CLI can exit before a detached verb. Keep the turn pending so
            // a restart re-reads the billing failure and still waits before saving the tree.
            if !self.verbs_of(&session).is_empty() || self.host.ending_ticket(&session) {
                return Ok(());
            }
            let exit = match recovery {
                Recovery::Running if self.hung(&session, slot.turn, true).is_none() => {
                    return Ok(());
                }
                Recovery::Running => {
                    self.turns.end(&session, slot.turn)?;
                    None
                }
                Recovery::Ended { exit, .. } => exit,
                Recovery::Interrupted | Recovery::NotStarted => None,
            };
            return self.finish(row, &turn, &events, exit, false, failure);
        }
        match recovery {
            Recovery::Running => {
                let reported_success = events.result_seen && !events.result_error;
                if let Some(quiet_s) = self.hung(&session, slot.turn, reported_success) {
                    let note = if reported_success {
                        format!(
                            "The worker's {} turn reported success. Its process stayed alive \
                             past the exit grace period after its last output or `ignite` \
                             command, so Ignite ended it.",
                            row.app,
                        )
                    } else {
                        format!(
                            "The worker's {} turn wrote nothing for {} minutes with no \
                             `ignite` command running, so the turn was ended.",
                            row.app,
                            (quiet_s / 60.0).round(),
                        )
                    };
                    self.release_hung(row, &turn, &events, &note)
                } else {
                    Ok(())
                }
            }
            Recovery::Ended { exit, ended } => self.finish(row, &turn, &events, exit, ended, None),
            // A run that is gone, or whose supervisor died without a result, was interrupted.
            Recovery::Interrupted | Recovery::NotStarted => {
                self.finish(row, &turn, &events, None, false, Some(TurnEnd::Interrupted))
            }
        }
    }

    /// Applies the effects of the lines after `turn.lines_applied` and records them as applied.
    fn apply_lines(
        &self,
        row: &mut CliSlot,
        mut turn: CliTurn,
        app: &dyn CliApp,
        text: &str,
        events: &TurnEvents,
    ) -> Result<CliTurn> {
        let applied = u32::try_from(turn.lines_applied).unwrap_or(0);
        if events.lines <= applied {
            return Ok(turn);
        }
        let before = app.read(first_lines(
            whole_lines(text),
            usize::try_from(applied).unwrap_or(0),
        ));
        let fresh = events.usage.get(before.usage.len()..).unwrap_or_default();
        if !fresh.is_empty() {
            self.effects.usage(&slot_of(row), fresh);
        }
        turn.lines_applied = i64::from(events.lines);
        turn.transcript = events.transcript.clone().or(turn.transcript);
        turn.model = events.model.clone().or(turn.model);
        turn.cli_version = events.cli_version.clone().or(turn.cli_version);
        turn.cost_usd = events.cost_usd.or(turn.cost_usd);
        if let Some(transcript) = &events.transcript {
            row.transcript = Some(transcript.clone());
        }
        let session = turn.session.clone();
        let number = turn.turn;
        self.database(|conn| {
            let transaction = conn.transaction()?;
            store::update_turn(&transaction, &turn)?;
            transaction.execute(
                "UPDATE cli_slots SET transcript = ?3 WHERE session = ?1 AND turn = ?2",
                rusqlite::params![session, number, row.transcript],
            )?;
            transaction.commit()?;
            Ok(())
        })?;
        Ok(turn)
    }

    /// How long a hung turn has been silent. A turn that reported a terminal result gets a short grace
    /// period to exit. Otherwise, live or unknown children get the longer silence limit.
    /// A running `ignite` verb or a command ending the ticket keeps the turn alive at any age,
    /// and silence counts only from the end of the session's last `ignite` command.
    fn hung(&self, session: &SessionId, turn: u32, exit_expected: bool) -> Option<f64> {
        // A verb's activity can leave the live list a moment before its caller sees the reply,
        // so a verb that ran through the whole grace period and ended just before this look
        // would otherwise read as an idle process. `quiet_since` is saved across restarts,
        // and `command` knows the exact end of a command this daemon ran.
        let last_command = self
            .host
            .command(session)
            .map(|command| command.since)
            .max(self.host.quiet_since(session));
        let grew_at = self.turns.grew_at(session, turn)?;
        let quiet_s = self
            .now()
            .seconds_since(last_command.map_or(grew_at, |at| at.max(grew_at)));
        let limit = if exit_expected {
            TURN_EXIT_GRACE_S
        } else {
            HANG_S
        };
        if quiet_s < limit || !self.verbs_of(session).is_empty() || self.host.ending_ticket(session)
        {
            return None;
        }
        if exit_expected || quiet_s >= HANG_ANYWAY_S {
            return Some(quiet_s);
        }
        // A process list that cannot be read counts as a live child until the longer limit.
        self.turns
            .process(session, turn)
            .and_then(|pid| self.host.running_under(pid, None))
            .is_some_and(|children| children.is_empty())
            .then_some(quiet_s)
    }

    /// Ends a hung turn's process, releases its ticket and frees the slot.
    fn release_hung(
        &self,
        row: &CliSlot,
        turn: &CliTurn,
        events: &TurnEvents,
        note: &str,
    ) -> Result<()> {
        let slot = slot_of(row);
        let Some(session) = slot.session.clone() else {
            return Ok(());
        };
        self.turns.end(&session, slot.turn)?;
        if let Some(ticket) = &slot.ticket
            && self.host.holders().get(&session) == Some(ticket)
        {
            self.host
                .release(&session, ticket, note, ReleaseCause::TakenBack)?;
        }
        self.effects.ended(&slot, &TurnEnd::Interrupted, events);
        self.close(
            row,
            turn,
            &TurnEnd::Interrupted,
            None,
            SlotState::Free,
            |_| {},
        )
        .map(|_| ())
    }

    /// Ends a turn that started another model than the slot asked for, releases its ticket
    /// and hides the model for [`super::HIDE_MODEL_S`].
    fn refuse_model(&self, row: &CliSlot, turn: &CliTurn, events: &TurnEvents) -> Result<()> {
        let slot = slot_of(row);
        let Some(session) = slot.session.clone() else {
            return Ok(());
        };
        let asked = row.model.clone().unwrap_or_default();
        let started = events.model.clone().unwrap_or_default();
        self.turns.end(&session, slot.turn)?;
        self.hide(&row.app, &asked);
        let note = format!(
            "The {} CLI started the model {started} when {asked} was asked for, so the turn was \
             ended before its first request.",
            row.app
        );
        if let Some(ticket) = &slot.ticket {
            self.host
                .release(&session, ticket, &note, ReleaseCause::TakenBack)?;
        }
        let end = TurnEnd::Unknown { why: note };
        self.close(row, turn, &end, None, SlotState::Free, |_| {})
            .map(|_| ())
    }
}
