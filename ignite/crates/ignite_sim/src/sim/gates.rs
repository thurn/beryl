//! The link between the agents part and the gate part. A worker asks for a gate by pushing a
//! [`state::GateRequest`] and waits for a [`GateReport`] under its session; the gate part takes a
//! [`gate::GateRequest`], runs it, and keeps its [`gate::GateOutcome`]. This module turns the one
//! into the other, calls [`Gate::land`] after a passed `land` gate, follows a landing through its
//! rechecks, a strict re-gate or a freeze, and writes the report the worker reads.
//!
//! Assumptions:
//!
//! - **The change.** A gate's areas and files are the snapshot ticket's (an original's, for a
//!   copy); a ticket the run filed has none. Its base is `staging`'s tip when the gate starts, as
//!   a worker rebases before `ignite land`.
//! - **Revisions.** A ticket's revision starts at 0 and goes up after each gate that failed,
//!   since the worker's fix loop changed its files. A strict re-gate after a stale landing keeps
//!   the revision, so its passed families carry over.
//! - **Express landings.** No request is express: which files make a change express is the
//!   repository's configuration, which the snapshot does not hold.
//! - **Trees.** A ticket leases a tree of its machine at its first gate, as a compiling lease,
//!   and keeps it until its claim ends (`Builds::lease`). A ticket that finds no free tree gates
//!   with none, so its builds cost nothing: the daemon would wait for a tree, which the snapshot
//!   records too rarely to model (each machine has as many tree slots as workers).
//! - **Fixes.** The defects a worker's fix loops removed are fixed (`Defects::fix`) when its next
//!   gate starts, before the gate decides its failures.
//! - **Recorded gates.** The recorded gate's check commands (class `land`, verb `check`, with a
//!   family) are summed by family into [`gate::GateRequest::recorded`], which the gate part
//!   ratio-adjusts. The recorded gate's listings and batches are not told apart: the snapshot
//!   keeps one row per command and no phase, so the gate part takes the family's start-up out of
//!   the sum.
//! - **Reports.** With `land.report = "stream"` each failed family is reported when its own check
//!   batch ends ([`GateOutcome::failed_at`]), and the worker is woken then, so its fix loop can
//!   start while the gate runs on. With `"first"` and `"all"` every failed family is reported
//!   when the gate ends. The defects the gate found are listed under the earliest reported
//!   family (the first by name among equals), since a fix loop removes every reported defect
//!   whichever family names it. A landing refused by the freeze waits, as `ignite land` does,
//!   and lands at the first event after the freeze lets it.

use std::collections::BTreeMap;

use crate::builds::Builds;
use crate::defects::Defects;
use crate::events::{CommitId, Effects, Event, SessionId, TicketId, TreeId};
use crate::gate::{self, Carry, Ctx, Gate, GateOutcome, LandStep};
use crate::scenario::Report;
use crate::snapshot::Snapshot;
use crate::state::{self, GateFailure, GateReport, State, TicketStatus};
use crate::time::SimTime;
use crate::world::Verb;

use ignite_core::protocol::Class;

/// Where a worker's gate is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The gate's commands run.
    Gating,
    /// The landing's rechecks run.
    Rechecking,
    /// The gate passed, and the freeze holds the landing.
    Frozen,
}

#[derive(Clone, Debug)]
struct Pending {
    req: gate::GateRequest,
    land: bool,
    phase: Phase,
}

/// The agents–gate link.
#[derive(Debug, Default)]
pub struct Gates {
    /// Each snapshot ticket's areas and files, by name.
    changes: BTreeMap<String, (Vec<String>, Vec<String>)>,
    pending: BTreeMap<SessionId, Pending>,
    revisions: BTreeMap<TicketId, u32>,
    leases: BTreeMap<TicketId, TreeId>,
}

impl Gates {
    pub fn new(snapshot: &Snapshot) -> Self {
        Gates {
            changes: snapshot
                .tickets
                .iter()
                .map(|t| (t.id.clone(), (t.areas.clone(), t.files.clone())))
                .collect(),
            ..Gates::default()
        }
    }

    /// Starts the gates workers asked for since the last event.
    pub fn take(
        &mut self,
        now: SimTime,
        gate: &mut Gate,
        builds: &mut Builds,
        defects: &mut Defects,
        state: &mut State,
        fx: &mut Effects,
    ) {
        for asked in std::mem::take(&mut state.gate_requests) {
            for defect in &asked.fixed {
                defects.fix(now, *defect, fx);
            }
            let req = self.request(&asked, builds, state);
            self.pending.insert(
                asked.session,
                Pending {
                    req: req.clone(),
                    land: asked.land,
                    phase: Phase::Gating,
                },
            );
            gate.gate(now, req, &mut Ctx { builds, defects }, state, fx);
        }
    }

    /// Answers every worker whose gate, rechecks or held landing has ended, and lets go of the
    /// trees of tickets whose claims have ended.
    pub fn poll(
        &mut self,
        now: SimTime,
        gate: &mut Gate,
        builds: &mut Builds,
        defects: &mut Defects,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let sessions: Vec<SessionId> = self.pending.keys().copied().collect();
        for s in sessions {
            if !state.sessions.contains_key(&s) {
                self.pending.remove(&s);
                continue;
            }
            let mut p = self.pending.remove(&s).expect("listed");
            let ticket = p.req.ticket;
            let ended = match p.phase {
                Phase::Gating => match gate.outcome(ticket).filter(|o| o.done && !o.recheck) {
                    None => {
                        stream_news(now, s, p.req.attempt, gate.running(ticket), state, fx);
                        false
                    }
                    Some(o) if !o.passed => {
                        *self.revisions.entry(ticket).or_default() += 1;
                        report(now, s, p.req.attempt, o, state, fx);
                        true
                    }
                    Some(o) if !p.land => {
                        report(now, s, p.req.attempt, o, state, fx);
                        true
                    }
                    Some(_) => land(now, s, &mut p, gate, builds, defects, state, fx),
                },
                Phase::Rechecking => match gate.outcome(ticket).filter(|o| o.done && o.recheck) {
                    None => false,
                    Some(o) => {
                        let mut o = o.clone();
                        if gate.landed(ticket).is_some() {
                            o.failed.clear();
                            o.failed_families.clear();
                        } else {
                            *self.revisions.entry(ticket).or_default() += 1;
                        }
                        report(now, s, p.req.attempt, &o, state, fx);
                        true
                    }
                },
                Phase::Frozen if state.landing_allowed(ticket) => {
                    land(now, s, &mut p, gate, builds, defects, state, fx)
                }
                Phase::Frozen => false,
            };
            if !ended {
                self.pending.insert(s, p);
            }
        }
        let over: Vec<TicketId> = self
            .leases
            .keys()
            .filter(|t| {
                !matches!(
                    state.tickets.get(t).map(|t| t.status),
                    Some(TicketStatus::Claimed(_))
                )
            })
            .copied()
            .collect();
        for ticket in over {
            if let Some(tree) = self.leases.remove(&ticket) {
                builds.trees.release(tree);
            }
        }
    }

    /// The gate part's request for a worker's.
    fn request(
        &mut self,
        asked: &state::GateRequest,
        builds: &mut Builds,
        state: &State,
    ) -> gate::GateRequest {
        let original = state
            .copies
            .get(&asked.ticket)
            .copied()
            .unwrap_or(asked.ticket);
        let (areas, files) = state
            .tickets
            .get(&original)
            .and_then(|t| self.changes.get(&t.name))
            .cloned()
            .unwrap_or_default();
        let tip = state.tip();
        let tree = if let Some(tree) = self.leases.get(&asked.ticket) {
            Some(*tree)
        } else {
            let leased = builds.lease(
                asked.machine,
                asked.ticket,
                tip.unwrap_or(CommitId(0)),
                true,
            );
            if let Some(tree) = leased {
                self.leases.insert(asked.ticket, tree);
            }
            leased
        };
        let mut req = gate::GateRequest::new(asked.ticket, asked.machine);
        req.session = Some(asked.session);
        req.tree = tree;
        req.attempt = asked.attempt;
        req.revision = self.revisions.get(&asked.ticket).copied().unwrap_or(0);
        req.areas = areas;
        req.files = files;
        req.base = tip;
        for c in &asked.recorded {
            if let (Class::Land, Verb::Check, Some(family)) = (c.class, c.verb, &c.family) {
                *req.recorded.entry(family.clone()).or_default() += c.cpu_s;
            }
        }
        req
    }
}

/// Lands `p`'s passed change; returns whether the worker has been answered.
#[allow(clippy::too_many_arguments)]
fn land(
    now: SimTime,
    s: SessionId,
    p: &mut Pending,
    gate: &mut Gate,
    builds: &mut Builds,
    defects: &mut Defects,
    state: &mut State,
    fx: &mut Effects,
) -> bool {
    let step = gate.land(now, &p.req, &mut Ctx { builds, defects }, state, fx);
    match step {
        LandStep::Landed(_) | LandStep::NoVerdict => {
            // `NoVerdict` cannot follow a passed gate; answering keeps the worker from waiting
            // for ever if it did.
            let passed = GateOutcome {
                done: true,
                passed: true,
                ..GateOutcome::default()
            };
            report(now, s, p.req.attempt, &passed, state, fx);
            true
        }
        LandStep::Rechecking => {
            p.phase = Phase::Rechecking;
            false
        }
        LandStep::Frozen => {
            p.phase = Phase::Frozen;
            false
        }
        LandStep::Stale => {
            p.req.carry = Some(Carry { base: p.req.base });
            p.req.base = state.tip();
            p.phase = Phase::Gating;
            gate.gate(now, p.req.clone(), &mut Ctx { builds, defects }, state, fx);
            false
        }
    }
}

/// Writes the worker's report from `outcome` and wakes it.
fn report(
    now: SimTime,
    s: SessionId,
    attempt: u32,
    outcome: &GateOutcome,
    state: &mut State,
    fx: &mut Effects,
) {
    let mut families = outcome.failed_families.clone();
    if families.is_empty() && !outcome.failed.is_empty() {
        families.extend(
            outcome
                .failed
                .iter()
                .map(|c| {
                    state
                        .checks
                        .get(c)
                        .map_or_else(|| c.clone(), |r| r.family.clone())
                })
                .take(1),
        );
    }
    let stream = state.scenario.land.report == Report::Stream;
    let stamped = families
        .into_iter()
        .map(|family| {
            let at = outcome
                .failed_at
                .get(&family)
                .copied()
                .filter(|_| stream)
                .unwrap_or(now)
                .min(now);
            (family, at)
        })
        .collect();
    state.gate_reports.insert(
        s,
        GateReport {
            attempt,
            failures: failures(stamped, outcome),
            ended: Some(now),
        },
    );
    fx.schedule(now, Event::AgentWake(s));
}

/// With `land.report = "stream"`, reports the failed families of a running gate whose batches
/// have ended since the last report, and wakes the worker.
fn stream_news(
    now: SimTime,
    s: SessionId,
    attempt: u32,
    running: Option<&GateOutcome>,
    state: &mut State,
    fx: &mut Effects,
) {
    let Some(outcome) = running else {
        return;
    };
    if state.scenario.land.report != Report::Stream || outcome.failed_at.is_empty() {
        return;
    }
    let known = state.gate_reports.get(&s).map_or(0, |r| r.failures.len());
    if known >= outcome.failed_at.len() {
        return;
    }
    let stamped = outcome
        .failed_at
        .iter()
        .map(|(family, at)| (family.clone(), *at))
        .collect();
    state.gate_reports.insert(
        s,
        GateReport {
            attempt,
            failures: failures(stamped, outcome),
            ended: None,
        },
    );
    fx.schedule(now, Event::AgentWake(s));
}

/// The failures of `outcome` at the times given, earliest first, with its defects under the
/// earliest.
fn failures(mut stamped: Vec<(String, SimTime)>, outcome: &GateOutcome) -> Vec<GateFailure> {
    stamped.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    stamped
        .into_iter()
        .enumerate()
        .map(|(i, (family, at))| GateFailure {
            family,
            at,
            defects: if i == 0 {
                outcome.defects.clone()
            } else {
                Vec::new()
            },
        })
        .collect()
}
