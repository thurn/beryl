//! The run's tickets as the agents part knows them: their recorded traces, their dependencies,
//! the tickets other parts file, redos of reverted landings, and the supply of copies that keeps
//! a saturated run's pool full.
//!
//! Assumptions:
//!
//! - **Fit window.** What the run draws from (the pools of recorded tickets that filed and
//!   supplied tickets take their traces from, and the loop library's traces) holds only tickets
//!   created before `sim.fit_to`: the snapshot's warm-up start to the end of the calibration
//!   window by default, whatever window the run measures. The replay itself is not a fit: with
//!   historical supply every recorded ticket and claim is replayed, the held-out days' too, as
//!   that is what a replay is. Evidence: the draws are uniform over some hundreds of tickets, so
//!   a few days' more or fewer move no share noticeably.
//! - **Recorded tickets.** Every snapshot ticket is in the run. One closed before the run starts
//!   is landed if it has commits and closed otherwise. A ticket is ready once it was created, its
//!   dependencies (`edges`) have landed or closed, and it has a recorded claim left to replay. A
//!   dependency on a ticket the snapshot does not hold counts as landed. A ticket with no
//!   recorded claim is never worked: there is nothing to replay.
//! - **Filed tickets by kind.** A ticket another part files takes the traces of a recorded
//!   ticket of the same kind, drawn uniformly: regression tickets are the `regressions` rows'
//!   tickets (the recorded repair of the same check when there is one); flaky tickets the
//!   tickets of `fix_outcomes` rows from `flaky`; justiciar tickets (and the master mover, which
//!   upkeep files as one) the tickets labeled `justiciar`; freeze recoveries (`emergency`) the
//!   tickets of `emergencies` rows that declared or imposed one; exploration findings the
//!   product tickets. Justiciar and recovery tickets stand in for each other, and so do
//!   regression and flaky tickets, when one kind has none; with neither, any recorded ticket
//!   that is not product work is drawn, and with none at all [`default_trace`] is used.
//! - **Check engineering.** A `[checks] replace.<family>.engineering_hours` ticket is filed at
//!   the start of the run with `engineering_hours` of think time and a landing: no recorded
//!   ticket wrote a replacement check.
//! - **Redos.** A ticket whose landing tip verification reverted replays its own recorded redo
//!   (its claims after a `reverts` row whose culprit is one of its commits) when it has one, and
//!   otherwise the redo claims of a recorded revert drawn uniformly. It counts as finished work
//!   for dispatch, as a reverted landing does.
//! - **Supply.** With `supply = "saturated"`, whenever fewer product tickets are ready than the
//!   floor, copies of recorded product tickets that have a recorded claim are added, drawn
//!   uniformly, each with its original's traces, epic and priority. A copy is not filed (it
//!   logs no `TicketFiled`), because it stands for product work like its original.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::events::{ClaimEnd, Effects, Event, FiledKind, Logged, TicketId};
use crate::rng::Rng;
use crate::scenario::{ReadyFloor, Supply};
use crate::snapshot::Snapshot;
use crate::state::{SimTicket, State, TicketStatus};
use crate::time::{SimTime, Span};

use super::trace::{self, GateStep, Segment, Step, Trace};

/// What the agents part knows of a ticket beyond [`SimTicket`].
#[derive(Clone, Debug, Default)]
pub(super) struct Info {
    pub created: SimTime,
    pub labels: Vec<String>,
    pub files: Vec<String>,
    /// A recorded regression ticket.
    pub regression: bool,
    /// The longest chain of tickets waiting behind it.
    pub chain: u32,
    pub deps: Vec<TicketId>,
}

/// The ticket kinds whose recorded tickets filed tickets draw from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pool {
    Regression,
    Flaky,
    Justiciar,
    Recovery,
    Product,
    Repair,
}

/// The trace of a filed ticket with nothing recorded to draw from: half an hour of work, then
/// a landing.
pub(super) fn default_trace() -> VecDeque<Trace> {
    work_then_land(Span::minutes(30))
}

fn work_then_land(think: Span) -> VecDeque<Trace> {
    VecDeque::from([Trace::from([
        Segment::Work(vec![Step::Think(think)]),
        Segment::Gate(GateStep {
            land: true,
            commands: Vec::new(),
            failed: Vec::new(),
        }),
        Segment::End(ClaimEnd::Landed),
    ])])
}

/// Every ticket's traces and facts.
#[derive(Debug)]
pub(super) struct Book {
    infos: BTreeMap<TicketId, Info>,
    /// The claims each ticket has left to replay.
    traces: BTreeMap<TicketId, VecDeque<Trace>>,
    /// Each recorded ticket's claims, for copies.
    recorded: BTreeMap<TicketId, VecDeque<Trace>>,
    /// Each recorded ticket's claims after its landing was reverted.
    redos: BTreeMap<TicketId, VecDeque<Trace>>,
    /// Tickets with saved, finished work, which dispatch offers first.
    finished: BTreeSet<TicketId>,
    /// Tickets that have landed in this run, so a reopened one is known as a redo.
    landed: BTreeSet<TicketId>,
    epics: BTreeMap<String, usize>,
    allocations: Vec<Vec<(SimTime, f64)>>,
    pools: BTreeMap<Pool, Vec<TicketId>>,
    /// The recorded regression ticket of each check.
    repairs: BTreeMap<String, TicketId>,
    /// The snapshot's tickets with their closing times, until `prime` puts them in the state.
    rows: Vec<(SimTicket, Option<SimTime>)>,
    supplied: u32,
    rng: Rng,
}

fn chain(
    t: TicketId,
    dependents: &BTreeMap<TicketId, Vec<TicketId>>,
    memo: &mut BTreeMap<TicketId, u32>,
    depth: u32,
) -> u32 {
    if let Some(&c) = memo.get(&t) {
        return c;
    }
    // A cycle in the edges would recurse forever; no real chain is this deep.
    if depth > 64 {
        return 0;
    }
    let c = dependents.get(&t).map_or(0, |list| {
        list.iter()
            .map(|d| 1 + chain(*d, dependents, memo, depth + 1))
            .max()
            .unwrap_or(0)
    });
    memo.insert(t, c);
    c
}

type Traces = BTreeMap<TicketId, VecDeque<Trace>>;

/// Every recorded ticket's claims, and of those the claims after its landing was reverted.
fn traces(snapshot: &Snapshot, index: &BTreeMap<&str, TicketId>) -> (Traces, Traces) {
    let failed = trace::failed_families(snapshot);
    let mut claims: Vec<_> = snapshot.claims.iter().collect();
    claims.sort_by_key(|c| (SimTime::from_timestamp(c.claimed), c.session.clone()));
    let mut recorded: BTreeMap<TicketId, VecDeque<Trace>> = BTreeMap::new();
    let mut redos: BTreeMap<TicketId, VecDeque<Trace>> = BTreeMap::new();
    for claim in claims {
        let Some(&t) = index.get(claim.ticket.as_str()) else {
            continue;
        };
        let cut = trace::cut(claim, snapshot, &failed);
        let ticket = &snapshot.tickets[t.0 as usize];
        let reverted = snapshot.reverts.iter().any(|r| {
            r.at <= claim.claimed
                && ticket
                    .commits
                    .iter()
                    .any(|c| c.starts_with(&r.culprit) || r.culprit.starts_with(c.as_str()))
        });
        if reverted {
            redos.entry(t).or_default().push_back(cut.clone());
        }
        recorded.entry(t).or_default().push_back(cut);
    }

    (recorded, redos)
}

/// The recorded tickets of each kind that have a claim, and the regression ticket of each check.
fn pools(
    snapshot: &Snapshot,
    index: &BTreeMap<&str, TicketId>,
    recorded: &Traces,
    fit_to: SimTime,
) -> (BTreeMap<Pool, Vec<TicketId>>, BTreeMap<String, TicketId>) {
    let mut repairs = BTreeMap::new();
    let mut pools: BTreeMap<Pool, Vec<TicketId>> = BTreeMap::new();
    let mut put = |pool: Pool, t: TicketId| {
        let list = pools.entry(pool).or_default();
        let fitted = SimTime::from_timestamp(snapshot.tickets[t.0 as usize].created) < fit_to;
        if fitted && recorded.contains_key(&t) && !list.contains(&t) {
            list.push(t);
        }
    };
    for r in &snapshot.regressions {
        if let Some(&t) = index.get(r.ticket.as_str()) {
            put(Pool::Regression, t);
            repairs.entry(r.check_name.clone()).or_insert(t);
        }
    }
    for f in snapshot.fix_outcomes.iter().filter(|f| f.source == "flaky") {
        if let Some(&t) = index.get(f.ticket.as_str()) {
            put(Pool::Flaky, t);
        }
    }
    for e in &snapshot.emergencies {
        if matches!(e.kind.as_str(), "declare" | "impose")
            && let Some(&t) = e.ticket.as_deref().and_then(|n| index.get(n))
        {
            put(Pool::Recovery, t);
        }
    }
    for (i, row) in snapshot.tickets.iter().enumerate() {
        let t = TicketId(u32::try_from(i).unwrap_or(u32::MAX));
        if row
            .labels
            .iter()
            .any(|l| l == ignite_core::dispatch::JUSTICIAR)
        {
            put(Pool::Justiciar, t);
        }
        put(
            if row.product {
                Pool::Product
            } else {
                Pool::Repair
            },
            t,
        );
    }

    (pools, repairs)
}

impl Book {
    pub fn new(snapshot: &Snapshot, fit_to: SimTime, seed: u64) -> Self {
        let index: BTreeMap<&str, TicketId> = snapshot
            .tickets
            .iter()
            .enumerate()
            .map(|(i, t)| {
                (
                    t.id.as_str(),
                    TicketId(u32::try_from(i).unwrap_or(u32::MAX)),
                )
            })
            .collect();
        let mut epics = BTreeMap::new();
        for t in &snapshot.tickets {
            if let Some(e) = &t.epic {
                let n = epics.len();
                epics.entry(e.clone()).or_insert(n);
            }
        }
        let mut allocations = vec![Vec::new(); epics.len()];
        for a in &snapshot.allocations {
            if let Some(&i) = epics.get(&a.epic) {
                allocations[i].push((SimTime::from_timestamp(a.at), a.allocation));
            }
        }
        for list in &mut allocations {
            list.sort_by_key(|(at, _)| *at);
        }

        let mut deps: BTreeMap<TicketId, Vec<TicketId>> = BTreeMap::new();
        let mut dependents: BTreeMap<TicketId, Vec<TicketId>> = BTreeMap::new();
        for e in &snapshot.edges {
            if let (Some(&t), Some(&d)) = (
                index.get(e.ticket.as_str()),
                index.get(e.depends_on.as_str()),
            ) {
                deps.entry(t).or_default().push(d);
                dependents.entry(d).or_default().push(t);
            }
        }

        let (recorded, redos) = traces(snapshot, &index);
        let (pools, repairs) = pools(snapshot, &index, &recorded, fit_to);
        let mut memo = BTreeMap::new();
        let regression_names: BTreeSet<&str> = snapshot
            .regressions
            .iter()
            .map(|r| r.ticket.as_str())
            .collect();
        let mut infos = BTreeMap::new();
        let mut rows = Vec::new();
        for (i, row) in snapshot.tickets.iter().enumerate() {
            let t = TicketId(u32::try_from(i).unwrap_or(u32::MAX));
            infos.insert(
                t,
                Info {
                    created: SimTime::from_timestamp(row.created),
                    labels: row.labels.clone(),
                    files: row.files.clone(),
                    regression: regression_names.contains(row.id.as_str()),
                    chain: chain(t, &dependents, &mut memo, 0),
                    deps: deps.get(&t).cloned().unwrap_or_default(),
                },
            );
            let closed = row.closed.map(SimTime::from_timestamp);
            // The status a ticket closed by the run's start has; `prime` decides.
            let done = if row.commits.is_empty() {
                TicketStatus::Closed
            } else {
                TicketStatus::Landed
            };
            rows.push((
                SimTicket {
                    id: t,
                    name: row.id.clone(),
                    epic: row.epic.clone(),
                    product: row.product,
                    priority: row.priority,
                    status: done,
                },
                closed,
            ));
        }
        Book {
            infos,
            traces: recorded.clone(),
            recorded,
            redos,
            finished: BTreeSet::new(),
            landed: BTreeSet::new(),
            epics,
            allocations,
            pools,
            repairs,
            rows,
            supplied: 0,
            rng: Rng::stream(seed, "agents.supply"),
        }
    }

    /// Every trace of a ticket created before `fit_to`, for the loop library.
    pub fn recorded(&self, fit_to: SimTime) -> impl Iterator<Item = &Trace> {
        self.recorded
            .iter()
            .filter(move |(t, _)| self.infos.get(t).is_some_and(|i| i.created < fit_to))
            .flat_map(|(_, traces)| traces)
    }

    /// Puts the snapshot's tickets in `state` at `now`, the run's start, and schedules each
    /// later ticket's readiness at its creation.
    pub fn prime(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        for (mut row, closed) in std::mem::take(&mut self.rows) {
            if closed.is_none_or(|c| c > now) {
                row.status = TicketStatus::Blocked;
            }
            let id = row.id;
            state.tickets.entry(id).or_insert(row);
            let info = &self.infos[&id];
            if info
                .labels
                .iter()
                .any(|l| crate::state::EMERGENCY_LABELS.contains(&l.as_str()))
            {
                state.emergency_labelled.insert(id);
            }
            let created = info.created;
            if created > now {
                fx.schedule(created, Event::TicketReady(id));
            }
            self.refresh(id, now, state);
        }
        let engineering: Vec<(String, f64)> = state
            .scenario
            .checks
            .replace
            .iter()
            .filter_map(|(family, r)| r.engineering_hours.map(|h| (family.clone(), h)))
            .collect();
        for (family, hours) in engineering {
            let id = state.file_ticket(
                format!("engineering-{family}"),
                false,
                2,
                FiledKind::CheckEngineering,
            );
            fx.log(
                now,
                Logged::TicketFiled {
                    ticket: id,
                    kind: FiledKind::CheckEngineering,
                },
            );
            self.infos.insert(
                id,
                Info {
                    created: now,
                    ..Info::default()
                },
            );
            self.traces
                .insert(id, work_then_land(Span::from_secs_f64(hours * 3600.0)));
        }
    }

    /// Makes `ticket` ready if it was waiting and nothing holds it back any more.
    pub fn refresh(&self, ticket: TicketId, now: SimTime, state: &mut State) {
        let Some(info) = self.infos.get(&ticket) else {
            return;
        };
        let deps_done = info.deps.iter().all(|d| {
            state
                .tickets
                .get(d)
                .is_none_or(|t| matches!(t.status, TicketStatus::Landed | TicketStatus::Closed))
        });
        if let Some(t) = state.tickets.get_mut(&ticket)
            && t.status == TicketStatus::Blocked
            && info.created <= now
            && deps_done
        {
            t.status = TicketStatus::Ready;
        }
    }

    /// The tickets that wait for `ticket`.
    pub fn dependents(&self, ticket: TicketId) -> Vec<TicketId> {
        self.infos
            .iter()
            .filter(|(_, i)| i.deps.contains(&ticket))
            .map(|(t, _)| *t)
            .collect()
    }

    pub fn info(&self, ticket: TicketId) -> Option<&Info> {
        self.infos.get(&ticket)
    }

    pub fn epics(&self) -> &BTreeMap<String, usize> {
        &self.epics
    }

    /// The allocation of epic number `epic` in force at `now`.
    pub fn allocation(&self, epic: usize, now: SimTime) -> Option<u32> {
        self.allocations
            .get(epic)?
            .iter()
            .rev()
            .find(|(at, _)| *at <= now)
            .map(|(_, a)| a.max(0.0).round() as u32)
    }

    pub fn has_trace(&self, ticket: TicketId) -> bool {
        self.traces.get(&ticket).is_some_and(|q| !q.is_empty())
    }

    pub fn finished(&self, ticket: TicketId) -> bool {
        self.finished.contains(&ticket)
    }

    /// The next claim's trace of `ticket`.
    pub fn take(&mut self, ticket: TicketId) -> Trace {
        self.finished.remove(&ticket);
        self.traces
            .get_mut(&ticket)
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| Trace::from([Segment::End(ClaimEnd::Released)]))
    }

    /// Saves the rest of a released claim's trace as finished work for the next claim.
    pub fn save(&mut self, ticket: TicketId, rest: Trace) {
        self.traces.entry(ticket).or_default().push_front(rest);
        self.finished.insert(ticket);
    }

    pub fn landed(&mut self, ticket: TicketId) {
        self.landed.insert(ticket);
    }

    /// Handles a `TicketReady` for a ticket the agents part did not make ready itself: a ticket
    /// another part filed, or a landed ticket that was reopened by a revert.
    pub fn arrived(&mut self, ticket: TicketId, now: SimTime, state: &mut State) {
        let ready = state
            .tickets
            .get(&ticket)
            .is_some_and(|t| t.status == TicketStatus::Ready);
        if let Some(&kind) = state.filed.get(&ticket)
            && !self.infos.contains_key(&ticket)
        {
            self.file(ticket, kind, now, state);
        } else if ready && self.landed.remove(&ticket) {
            self.redo(ticket);
        } else {
            self.refresh(ticket, now, state);
        }
    }

    fn file(&mut self, ticket: TicketId, kind: FiledKind, now: SimTime, state: &mut State) {
        let repair = state
            .regressions
            .iter()
            .find(|r| r.ticket == ticket)
            .and_then(|r| self.repairs.get(&r.check))
            .copied();
        let order: &[Pool] = match kind {
            FiledKind::Regression => &[Pool::Regression, Pool::Flaky, Pool::Repair],
            FiledKind::Flaky => &[Pool::Flaky, Pool::Regression, Pool::Repair],
            FiledKind::Justiciar | FiledKind::MasterMover => {
                &[Pool::Justiciar, Pool::Recovery, Pool::Repair]
            }
            FiledKind::Emergency => &[Pool::Recovery, Pool::Justiciar, Pool::Repair],
            FiledKind::Exploration | FiledKind::CheckEngineering => &[Pool::Product],
        };
        let original = repair.or_else(|| {
            let pool = order
                .iter()
                .filter_map(|p| self.pools.get(p))
                .find(|list| !list.is_empty())?;
            Some(pool[self.rng.below(pool.len() as u64) as usize])
        });
        let traces = match original {
            Some(o) => {
                state.copies.insert(ticket, o);
                self.recorded.get(&o).cloned().unwrap_or_else(default_trace)
            }
            None => default_trace(),
        };
        let files = original
            .and_then(|o| self.infos.get(&o))
            .map(|i| i.files.clone())
            .unwrap_or_default();
        self.infos.insert(
            ticket,
            Info {
                created: now,
                files,
                regression: kind == FiledKind::Regression,
                ..Info::default()
            },
        );
        self.traces.insert(ticket, traces);
    }

    fn redo(&mut self, ticket: TicketId) {
        let traces = match self.redos.get(&ticket) {
            Some(own) if !own.is_empty() => own.clone(),
            _ if !self.redos.is_empty() => {
                let all: Vec<&VecDeque<Trace>> = self.redos.values().collect();
                all[self.rng.below(all.len() as u64) as usize].clone()
            }
            _ => self
                .recorded
                .get(&ticket)
                .and_then(|q| q.back().cloned())
                .map_or_else(default_trace, |t| VecDeque::from([t])),
        };
        self.traces.insert(ticket, traces);
        self.finished.insert(ticket);
    }

    /// Adds copies of recorded product tickets until `floor` product tickets are offerable.
    pub fn supply(&mut self, now: SimTime, slots: u32, state: &mut State) {
        if state.scenario.sim.supply != Supply::Saturated {
            return;
        }
        let floor = match state.scenario.sim.ready_floor {
            ReadyFloor::Count(n) => n,
            ReadyFloor::SlotsTimes(x) => (x * f64::from(slots)).ceil() as u32,
        };
        let Some(pool) = self
            .pools
            .get(&Pool::Product)
            .filter(|p| !p.is_empty())
            .cloned()
        else {
            return;
        };
        let mut ready = state
            .tickets
            .values()
            .filter(|t| t.product && t.status == TicketStatus::Ready && self.has_trace(t.id))
            .count() as u32;
        while ready < floor {
            let original = pool[self.rng.below(pool.len() as u64) as usize];
            let from = state.tickets[&original].clone();
            self.supplied += 1;
            let id = TicketId(state.tickets.keys().next_back().map_or(0, |t| t.0 + 1));
            state.tickets.insert(
                id,
                SimTicket {
                    id,
                    name: format!("{}~{}", from.name, self.supplied),
                    epic: from.epic,
                    product: true,
                    priority: from.priority,
                    status: TicketStatus::Ready,
                },
            );
            state.copies.insert(id, original);
            let mut info = self.infos[&original].clone();
            info.created = now;
            info.deps.clear();
            info.chain = 0;
            self.infos.insert(id, info);
            self.traces.insert(id, self.recorded[&original].clone());
            ready += 1;
        }
    }
}
