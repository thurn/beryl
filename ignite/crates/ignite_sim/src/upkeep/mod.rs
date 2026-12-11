//! The simulator's `upkeep` part: the freeze, the master mover, the justiciar, emergencies and
//! exploration. It follows the hub's upkeep pass ("The landings freeze", "The justiciar" and
//! "Exploration checks" in `docs/ignite.md`).
//!
//! Assumptions:
//!
//! - A pass runs every 60 simulated seconds, starting 60 seconds after the first event upkeep
//!   sees (or at the first `UpkeepPass` it is sent). A pass that arrives less than 60 seconds
//!   after the last is ignored and schedules nothing, so a second chain of passes dies out.
//! - Master lag is the age of the oldest commit on `staging` that `master` lacks. A threshold is
//!   met when the lag is at least that long, so a landing at a pass boundary freezes at exactly
//!   the threshold.
//! - The freeze is not held back for another emergency's sake beyond "none is in force"; the
//!   hub's extra rule about a silent machine has no counterpart because the simulator has no
//!   silent machines. The freeze ends at the first pass after `master` reaches the newest commit
//!   that existed when it was declared, or when the freeze is switched off. Its recovery ticket
//!   is closed then unless a worker holds it, as the hub does.
//! - Tickets are filed into `State::tickets` as ready and announced with `TicketReady`; the
//!   agents part gives them a trace drawn from recorded tickets of the same kind, so upkeep never
//!   decides how long one takes. Landing during a freeze is decided by `State::landing_allowed`.
//! - The justiciar ticket is closed, if no worker holds it, once `master` has no lag. While it
//!   is open `State::tip_urgency` says the tip round's work is an emergency.
//! - The master mover files a ticket only while some unfixed defect sits on a commit `master`
//!   lacks, since otherwise the lag has another cause and a landing could fix nothing. When its
//!   ticket lands, upkeep marks the oldest such defect fixed. It files its ticket as a
//!   justiciar ticket so that it may land during a freeze.
//! - Recovery, justiciar and mover tickets are P0 and not product work.
//! - **No refiling at once.** After a justiciar ticket ends (landed or closed), no new one is
//!   filed for two hours (`REFILE_AFTER`), as "The justiciar" says: a worker closed one for that
//!   landing less than two hours ago and found nothing to fix, or landed a fix `master` has not
//!   yet shown. A pass notices the end, so the hold starts at the pass that sees it. The mover has
//!   no counterpart in Ignite; after its ticket ends it files no new one until the lag has fallen
//!   below its threshold and passed it again.
//! - **Regressions stand in for the justiciar.** While a ticket the run filed as a regression is
//!   open and the lag is under four hours (`REGRESSION_JUDGED_UNTIL`), no master-lag justiciar
//!   ticket is filed. Upkeep's judging of each regression (comments, per-regression justiciar
//!   tickets for stalled ones) is not modelled: the worker pool already treats regression tickets
//!   as urgent, and no snapshot row says what the judging cost. Snapshot regression tickets
//!   replayed from history are not counted, since the run does not know when they open.
//! - **Postmortem.** A lag of six hours (`POSTMORTEM_AFTER`, whatever `freeze_after_hours` is,
//!   freeze off included) files one P1 justiciar-kind ticket per stall, a stall being the run
//!   of lag that begins with the same oldest commit that `master` lacks. Its dependency on the
//!   recovery ticket is not modelled.
//! - **Freeze ticket kept open.** A worker that closes the recovery ticket while the freeze
//!   stands is refused by `ignite close`; the pass puts such a ticket back to ready. A session
//!   that ends the freeze early, and the rule that no freeze is declared again until `master`
//!   has caught up, are not modelled: the run has no session that ends a freeze, and after a
//!   catch-up a new freeze needs a new wait anyway.

mod explore;
#[cfg(test)]
mod tests;

use crate::events::{CommitId, DefectId, Effects, Event, FiledKind, Logged, Part, TicketId};
use crate::scenario::Scenario;
use crate::snapshot::Snapshot;
use crate::state::{Emergency, State, TicketStatus};
use crate::time::{SimTime, Span};

use explore::Exploration;

const PASS: Span = Span::seconds(60);
/// How long no new master-lag justiciar ticket is filed after one ended.
const REFILE_AFTER: Span = Span::seconds(2 * 3600);
/// A lag under this is left to open regression tickets, not a justiciar ticket.
const REGRESSION_JUDGED_UNTIL: Span = Span::seconds(4 * 3600);
/// A lag of this files a postmortem ticket, whether or not it freezes landings.
const POSTMORTEM_AFTER: Span = Span::seconds(6 * 3600);

/// A declared freeze.
#[derive(Debug)]
struct Freeze {
    ticket: TicketId,
    /// The newest commit on `staging` when it was declared; `master` reaching it ends the freeze.
    mark: CommitId,
}

/// The upkeep part.
#[derive(Debug)]
pub struct Upkeep {
    started: bool,
    last_pass: Option<SimTime>,
    freeze: Option<Freeze>,
    mover: Option<TicketId>,
    /// No justiciar ticket is filed before this time.
    justiciar_hold: Option<SimTime>,
    /// Whether the lag has been under the mover's threshold since its last ticket ended.
    mover_rearmed: bool,
    /// The oldest commit `master` lacked when the last postmortem was filed.
    postmortem_for: Option<CommitId>,
    filed: u32,
    exploration: Exploration,
}

impl Upkeep {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        let fit_to = scenario
            .fit_to()
            .unwrap_or(SimTime::from_timestamp(snapshot.meta.window_to));
        Upkeep {
            started: false,
            last_pass: None,
            freeze: None,
            mover: None,
            justiciar_hold: None,
            mover_rearmed: true,
            postmortem_for: None,
            filed: 0,
            exploration: Exploration::new(snapshot, fit_to, seed),
        }
    }

    fn file(
        &mut self,
        now: SimTime,
        what: &str,
        kind: FiledKind,
        priority: i64,
        state: &mut State,
        fx: &mut Effects,
    ) -> TicketId {
        self.filed += 1;
        let id = state.file_ticket(
            format!("upkeep-{what}-{}", self.filed),
            false,
            priority,
            kind,
        );
        fx.schedule(now, Event::TicketReady(id));
        fx.log(now, Logged::TicketFiled { ticket: id, kind });
        id
    }

    fn pass(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        let lag = oldest_lacking(state).map(|at| now - at);
        let longer_than = |hours: Option<f64>, scale: f64| {
            hours
                .zip(lag)
                .is_some_and(|(h, lag)| lag >= Span::from_secs_f64(h * scale))
        };
        let upkeep = state.scenario.upkeep.clone();

        self.finish_mover(now, state, fx);
        if lag.is_none() {
            // `master` holds everything: a justiciar ticket nobody holds has nothing left to do.
            if let Some(id) = state.justiciar.filter(|t| !is_claimed(state, *t)) {
                state
                    .tickets
                    .get_mut(&id)
                    .expect("a filed ticket exists")
                    .status = TicketStatus::Closed;
                // Upkeep's own close is not a worker's: no hold follows it.
                state.justiciar = None;
            }
        }
        let justiciar_open = state.justiciar.is_some_and(|t| state.is_open(t));
        if state.justiciar.is_some() && !justiciar_open {
            // The ticket ended (landed, or closed by its worker): hold off refiling.
            state.justiciar = None;
            self.justiciar_hold = Some(now + REFILE_AFTER);
        }
        let regressions_open = state
            .filed
            .iter()
            .any(|(t, k)| *k == FiledKind::Regression && state.is_open(*t));
        let judged = regressions_open && lag.is_some_and(|l| l < REGRESSION_JUDGED_UNTIL);
        if longer_than(upkeep.justiciar_after_hours.value(), 3600.0)
            && state.justiciar.is_none()
            && !judged
            && self.justiciar_hold.is_none_or(|h| now >= h)
        {
            state.justiciar = Some(self.file(now, "justiciar", FiledKind::Justiciar, 0, state, fx));
        }
        self.postmortem(now, lag, state, fx);
        let mover_due = longer_than(upkeep.master_mover_after_minutes.value(), 60.0);
        if !mover_due {
            self.mover_rearmed = true;
        }
        if mover_due
            && self.mover_rearmed
            && !self.mover.is_some_and(|t| state.is_open(t))
            && holding_defect(state).is_some()
        {
            self.mover = Some(self.file(now, "master-mover", FiledKind::MasterMover, 0, state, fx));
        }
        self.run_freeze(
            now,
            longer_than(upkeep.freeze_after_hours.value(), 3600.0),
            state,
            fx,
        );
        self.exploration.pass(now, state, fx);
    }

    /// Marks the oldest holding defect fixed when the master mover's ticket has landed.
    fn finish_mover(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        let Some(id) = self.mover else { return };
        match state.tickets.get(&id).map(|t| t.status) {
            Some(TicketStatus::Landed) => {
                if let Some(defect) = holding_defect(state) {
                    state.fixed_defects.insert(defect);
                    fx.log(now, Logged::DefectFixed { defect });
                }
                self.mover = None;
            }
            Some(TicketStatus::Closed) | None => self.mover = None,
            Some(_) => return,
        }
        if self.mover.is_none() {
            self.mover_rearmed = false;
        }
    }

    /// Files one P1 postmortem per stall once the lag reaches six hours.
    fn postmortem(&mut self, now: SimTime, lag: Option<Span>, state: &mut State, fx: &mut Effects) {
        let Some(lag) = lag else { return };
        let first = state.master.map_or(0, |m| m.0 as usize + 1);
        let Some(oldest) = state.staging.get(first).map(|c| c.id) else {
            return;
        };
        if lag >= POSTMORTEM_AFTER && self.postmortem_for != Some(oldest) {
            self.postmortem_for = Some(oldest);
            self.file(now, "postmortem", FiledKind::Justiciar, 1, state, fx);
        }
    }

    fn run_freeze(&mut self, now: SimTime, lagging: bool, state: &mut State, fx: &mut Effects) {
        if let Some(freeze) = &self.freeze {
            let ticket = freeze.ticket;
            if let Some(t) = state.tickets.get_mut(&ticket)
                && t.status == TicketStatus::Closed
                && state.scenario.upkeep.freeze_after_hours.value().is_some()
                && state.master.is_none_or(|m| m.0 < freeze.mark.0)
            {
                // `ignite close` refuses the recovery ticket until `master` has caught up.
                t.status = TicketStatus::Ready;
                fx.schedule(now, Event::TicketReady(ticket));
            }
            let caught_up = state.master.is_some_and(|m| m.0 >= freeze.mark.0);
            let switched_off = state.scenario.upkeep.freeze_after_hours.value().is_none();
            if caught_up || switched_off {
                let ticket = freeze.ticket;
                self.freeze = None;
                state.frozen = false;
                if state
                    .emergency
                    .as_ref()
                    .is_some_and(|e| e.ticket == Some(ticket))
                {
                    state.emergency = None;
                }
                if !is_claimed(state, ticket)
                    && let Some(t) = state.tickets.get_mut(&ticket)
                {
                    t.status = TicketStatus::Closed;
                }
                fx.log(now, Logged::FreezeEnded);
            }
        } else if lagging && state.emergency.is_none() {
            let mark = state.tip().expect("lag means a commit is waiting");
            let ticket = self.file(now, "freeze", FiledKind::Emergency, 0, state, fx);
            state.frozen = true;
            state.emergency = Some(Emergency {
                ticket: Some(ticket),
                since: now,
            });
            self.freeze = Some(Freeze { ticket, mark });
            fx.log(now, Logged::FreezeStarted);
        }
    }
}

/// When the oldest commit that `master` lacks reached `staging`.
fn oldest_lacking(state: &State) -> Option<SimTime> {
    let first = state.master.map_or(0, |m| m.0 as usize + 1);
    state.staging.get(first).map(|c| c.at)
}

/// The oldest unfixed defect on a commit `master` lacks.
fn holding_defect(state: &State) -> Option<DefectId> {
    let first = state.master.map_or(0, |m| m.0 as usize + 1);
    state
        .staging
        .iter()
        .skip(first)
        .flat_map(|c| c.defects.iter().copied())
        .find(|d| !state.fixed_defects.contains(d))
}

fn is_claimed(state: &State, ticket: TicketId) -> bool {
    matches!(
        state.tickets.get(&ticket).map(|t| t.status),
        Some(TicketStatus::Claimed(_))
    )
}

impl Part for Upkeep {
    fn handle(&mut self, now: SimTime, ev: &Event, state: &mut State, fx: &mut Effects) {
        match ev {
            Event::UpkeepPass => {
                if self.last_pass.is_some_and(|last| now < last + PASS) {
                    return;
                }
                self.started = true;
                self.last_pass = Some(now);
                self.pass(now, state, fx);
                fx.schedule(now + PASS, Event::UpkeepPass);
            }
            Event::CommandStopped { id, cpu_s } => self.exploration.stopped(*id, *cpu_s),
            Event::CommandDone(id) => self.exploration.done(now, *id, state, fx),
            _ => {}
        }
        if !self.started {
            self.started = true;
            fx.schedule(now + PASS, Event::UpkeepPass);
        }
    }
}
