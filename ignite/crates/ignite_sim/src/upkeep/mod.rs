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
    filed: u32,
    exploration: Exploration,
}

impl Upkeep {
    pub fn new(snapshot: &Snapshot, _scenario: &Scenario, seed: u64) -> Self {
        Upkeep {
            started: false,
            last_pass: None,
            freeze: None,
            mover: None,
            filed: 0,
            exploration: Exploration::new(snapshot, seed),
        }
    }

    fn file(
        &mut self,
        now: SimTime,
        what: &str,
        kind: FiledKind,
        state: &mut State,
        fx: &mut Effects,
    ) -> TicketId {
        self.filed += 1;
        let id = state.file_ticket(format!("upkeep-{what}-{}", self.filed), false, 0, kind);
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
            }
            if state.justiciar.is_some_and(|t| !state.is_open(t)) {
                state.justiciar = None;
            }
        }
        if longer_than(upkeep.justiciar_after_hours.value(), 3600.0)
            && !state.justiciar.is_some_and(|t| state.is_open(t))
        {
            state.justiciar = Some(self.file(now, "justiciar", FiledKind::Justiciar, state, fx));
        }
        if longer_than(upkeep.master_mover_after_minutes.value(), 60.0)
            && !self.mover.is_some_and(|t| state.is_open(t))
            && holding_defect(state).is_some()
        {
            self.mover = Some(self.file(now, "master-mover", FiledKind::MasterMover, state, fx));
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
            Some(_) => {}
        }
    }

    fn run_freeze(&mut self, now: SimTime, lagging: bool, state: &mut State, fx: &mut Effects) {
        if let Some(freeze) = &self.freeze {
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
            let ticket = self.file(now, "freeze", FiledKind::Emergency, state, fx);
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
            Event::CommandDone(id) => self.exploration.done(now, *id, state, fx),
            _ => {}
        }
        if !self.started {
            self.started = true;
            fx.schedule(now + PASS, Event::UpkeepPass);
        }
    }
}
