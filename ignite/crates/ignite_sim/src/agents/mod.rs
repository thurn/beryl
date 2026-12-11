//! The simulator's `agents` part: workers, dispatch of ready tickets to them, the replay of each
//! claim's recorded commands, fix loops after a failed gate, and the supply of tickets.
//!
//! A worker replays its claim's trace ([`trace`]): it sleeps each think gap, scaled by
//! `workers.think_scale`, issues the next command and waits for its `CommandDone`. At a gate it
//! asks the gate part for the gate through [`State::gate_requests`] and waits for the answer in
//! [`State::gate_reports`]. Dispatch is in [`offer`], and the tickets, filed tickets, redos and
//! supply are in [`supply`]. Each of those modules lists its own assumptions.
//!
//! Assumptions:
//!
//! - **Think time does not depend on load**: the agent's model runs elsewhere. Commands are
//!   re-timed by the world. A worker command keeps its recorded CPU seconds: the builds part's
//!   cost model is what would ratio-adjust a build, and it answers for the gate's builds, not for
//!   a worker's own commands, whose inputs the snapshot does not record.
//! - **Changed outcomes.** When a gate passes in the run, the fix loop that followed it in
//!   history is dropped and the trace goes on to its next gate; a `land` gate that passes lands
//!   the ticket and ends the claim, dropping the rest of the trace. When a gate fails, the
//!   recorded loop after it is replayed if its families include one that failed now; otherwise
//!   a loop is drawn from the library ([`trace::LoopLibrary`]) for the first failed family, and
//!   the same gate is asked for again after it. The loop removes every defect the gate reported.
//! - **Reporting.** With `land.report = "first"` the gate reports one family and each costs its
//!   own gate and loop. With `"all"` one loop fixes every reported family, its length the drawn
//!   loop's times `1 + 0.25 * (families - 1)` ([`SEVERAL_FAMILIES`]): the snapshot records no
//!   `ignite check` gate with several failed families' loops apart, so no better factor can be
//!   fitted yet. With `"stream"` the loop starts at the first reported failure while the gate
//!   runs on; when the drawn loop ends, every failure reported by then joins it, and the loop is
//!   lengthened by the same factor for the families that joined.
//! - **Freeze.** A worker whose `land` would be refused by the landings freeze
//!   (`State::landing_allowed`) asks for no gate. With `upkeep.on_freeze = "hold"` it keeps its
//!   ticket and tries again at each upkeep pass; with `"release"` it releases the ticket with
//!   the rest of its trace saved, and the next worker to claim it starts at that gate, offered
//!   first as finished work. The same holds after a gate: a passed `land` gate whose landing the
//!   freeze refuses (when it starts or when its rechecks pass) holds the worker under `"hold"`,
//!   and under `"release"` answers it with a frozen report, on which it releases the ticket the
//!   same way.
//! - **Dispatch** runs whenever a ticket becomes ready, a claim ends, the scenario changes, and
//!   at each upkeep pass (so that a machine's change of state takes effect within a minute).
//!   A claim starts the moment dispatch hands the ticket over.

pub mod offer;
pub mod supply;
pub mod trace;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, VecDeque};

use crate::events::{
    ClaimEnd, CommandId, DefectId, Effects, Event, Logged, MachineId, Part, SessionId, TicketId,
};
use crate::rng::Rng;
use crate::scenario::{OnFreeze, Report, Scenario};
use crate::snapshot::Snapshot;
use crate::state::{GateRequest, SimSession, State, TicketStatus};
use crate::time::{SimTime, Span};
use crate::world::{CommandSpec, Verb};

use offer::{Offer, Seat};
use supply::Book;
use trace::{GateStep, LoopLibrary, RecordedCommand, Segment, Step, Trace};

/// How much longer a loop that fixes several families is, per family beyond the first.
pub const SEVERAL_FAMILIES: f64 = 0.25;

/// Command ids of worker and gate-request commands start here, apart from other parts' ranges.
const ID_BASE: u64 = 1 << 60;

/// What a worker waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wait {
    /// Nothing: the worker is between steps.
    Nothing,
    Think(SimTime),
    Command(CommandId),
    /// The answer to its gate request.
    Gate,
    /// A freeze to end before its `land`.
    Freeze,
}

/// A streamed fix loop under way.
#[derive(Clone, Debug)]
struct Streaming {
    gate: GateStep,
    /// The drawn loop's length, which lengthens per joining family.
    base: Span,
    /// Whether the loop has been lengthened for the families that joined.
    lengthened: bool,
    /// Whether the loop came from the trace, so the trace's next gate follows it.
    recorded: bool,
}

#[derive(Clone, Debug)]
struct Worker {
    ticket: TicketId,
    machine: MachineId,
    slot: usize,
    trace: Trace,
    steps: VecDeque<Step>,
    wait: Wait,
    /// The gate asked for and not yet answered.
    gate: Option<GateStep>,
    stream: Option<Streaming>,
    /// Defects fixed by loops since the last gate.
    fixed: Vec<DefectId>,
}

/// One worker slot of a machine.
#[derive(Clone, Debug, Default)]
struct Slot {
    session: Option<SessionId>,
    /// The files of the last ticket it worked.
    last_files: Vec<String>,
}

/// The agents part.
pub struct Agents {
    book: Book,
    library: LoopLibrary,
    seats: Vec<Seat>,
    slots: BTreeMap<MachineId, Vec<Slot>>,
    workers: BTreeMap<SessionId, Worker>,
    commands: BTreeMap<CommandId, SessionId>,
    attempts: BTreeMap<TicketId, u32>,
    next_command: u64,
    next_session: u32,
    rng: Rng,
    primed: bool,
    /// A claim ended since dispatch last ran.
    dirty: bool,
    /// The worker counts last logged per machine.
    logged: BTreeMap<MachineId, (u32, u32)>,
}

impl Agents {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        let fit_to = scenario
            .fit_to()
            .unwrap_or(SimTime::from_timestamp(snapshot.meta.window_to));
        let book = Book::new(snapshot, fit_to, seed);
        let library = LoopLibrary::new(book.recorded(fit_to));
        Agents {
            seats: Seat::all(snapshot),
            book,
            library,
            slots: BTreeMap::new(),
            workers: BTreeMap::new(),
            commands: BTreeMap::new(),
            attempts: BTreeMap::new(),
            next_command: ID_BASE,
            next_session: 0,
            rng: Rng::stream(seed, "agents.loops"),
            primed: false,
            dirty: false,
            logged: BTreeMap::new(),
        }
    }

    fn command_id(&mut self) -> CommandId {
        let id = CommandId(self.next_command);
        self.next_command += 1;
        id
    }

    fn spec(&mut self, s: SessionId, command: &RecordedCommand) -> CommandSpec {
        let w = &self.workers[&s];
        let (ticket, machine) = (w.ticket, w.machine);
        let parallel = command.parallel();
        CommandSpec {
            id: self.command_id(),
            machine,
            class: command.class,
            urgency: None,
            verb: command.verb,
            family: command.family.clone(),
            ticket: Some(ticket),
            session: Some(s),
            tree: None,
            cores_asked: (parallel.ceil() as u32).max(1),
            cpu_s: command.cpu_s,
            max_parallel: parallel,
            shrinks: command.verb == Verb::Build,
            on_tip_reserve: false,
            resources: Vec::new(),
        }
    }

    /// Replays `s`'s trace until it has something to wait for.
    fn advance(&mut self, s: SessionId, now: SimTime, state: &mut State, fx: &mut Effects) {
        loop {
            let Some(w) = self.workers.get_mut(&s) else {
                return;
            };
            if let Some(step) = w.steps.pop_front() {
                match step {
                    Step::Think(span) => {
                        let scaled = span.as_secs_f64() * state.scenario.workers.think_scale;
                        let span = Span::from_secs_f64(scaled);
                        if span == Span::ZERO {
                            continue;
                        }
                        w.wait = Wait::Think(now + span);
                        fx.schedule(now + span, Event::AgentWake(s));
                    }
                    Step::Run(command) => {
                        let spec = self.spec(s, &command);
                        let w = self.workers.get_mut(&s).expect("checked");
                        w.wait = Wait::Command(spec.id);
                        self.commands.insert(spec.id, s);
                        fx.start(spec);
                    }
                }
                return;
            }
            if w.stream.is_some() {
                self.stream_end(s, now, state);
                continue;
            }
            match w.trace.pop_front() {
                Some(
                    Segment::Work(steps)
                    | Segment::Conflict(steps)
                    | Segment::FixLoop { steps, .. },
                ) => w.steps = steps.into(),
                Some(Segment::Gate(gate)) => {
                    let ticket = w.ticket;
                    if gate.land && !state.landing_allowed(ticket) {
                        match state.scenario.upkeep.on_freeze {
                            OnFreeze::Hold => {
                                w.trace.push_front(Segment::Gate(gate));
                                w.wait = Wait::Freeze;
                            }
                            OnFreeze::Release => {
                                let mut rest = std::mem::take(&mut w.trace);
                                rest.push_front(Segment::Gate(gate));
                                self.book.save(ticket, rest);
                                self.end(s, ClaimEnd::Released, now, state, fx);
                            }
                        }
                        return;
                    }
                    self.ask_gate(s, gate, state);
                    return;
                }
                Some(Segment::End(how)) => {
                    self.end(s, how, now, state, fx);
                    return;
                }
                None => {
                    self.end(s, ClaimEnd::Released, now, state, fx);
                    return;
                }
            }
        }
    }

    fn ask_gate(&mut self, s: SessionId, gate: GateStep, state: &mut State) {
        let recorded: Vec<CommandSpec> = gate.commands.iter().map(|c| self.spec(s, c)).collect();
        let w = self.workers.get_mut(&s).expect("a worker asks");
        let attempt = self.attempts.entry(w.ticket).or_default();
        *attempt += 1;
        state.gate_reports.remove(&s);
        state.gate_requests.push(GateRequest {
            session: s,
            ticket: w.ticket,
            machine: w.machine,
            attempt: *attempt,
            land: gate.land,
            recorded,
            recorded_failures: gate.failed.clone(),
            fixed: std::mem::take(&mut w.fixed),
        });
        w.gate = Some(gate);
        w.wait = Wait::Gate;
    }

    /// Reads `s`'s gate report at `now` and acts on what has come.
    fn gate_news(&mut self, s: SessionId, now: SimTime, state: &mut State, fx: &mut Effects) {
        let Some(report) = state.gate_reports.get(&s) else {
            return;
        };
        let seen: Vec<_> = report
            .failures
            .iter()
            .filter(|f| f.at <= now)
            .cloned()
            .collect();
        let ended = report.ended.is_some_and(|e| e <= now);
        let stream = state.scenario.land.report == Report::Stream;
        let streamed = stream && !seen.is_empty();
        if !ended && !streamed {
            return;
        }
        let w = self.workers.get_mut(&s).expect("a worker waits");
        let gate = w.gate.take().expect("a gate was asked for");
        if ended && report.frozen {
            // The gate passed and the freeze refused its landing under `on_freeze = "release"`:
            // release the ticket with its work kept, the gate first, as before a gate.
            state.gate_reports.remove(&s);
            let mut rest = std::mem::take(&mut w.trace);
            rest.push_front(Segment::Gate(gate));
            self.book.save(w.ticket, rest);
            self.end(s, ClaimEnd::Released, now, state, fx);
            return;
        }
        if seen.is_empty() {
            state.gate_reports.remove(&s);
            if gate.land {
                self.end(s, ClaimEnd::Landed, now, state, fx);
                return;
            }
            while matches!(w.trace.front(), Some(Segment::FixLoop { .. })) {
                w.trace.pop_front();
            }
            w.wait = Wait::Nothing;
            self.advance(s, now, state, fx);
            return;
        }
        let mut families: Vec<String> = Vec::new();
        for f in &seen {
            if !families.contains(&f.family) {
                families.push(f.family.clone());
            }
        }
        let recorded_loop = match w.trace.front() {
            Some(Segment::FixLoop { families: f, .. }) => f.iter().any(|x| families.contains(x)),
            _ => false,
        };
        let base = if recorded_loop {
            match w.trace.pop_front() {
                Some(Segment::FixLoop { steps, .. }) => steps,
                _ => unreachable!("checked above"),
            }
        } else {
            while matches!(w.trace.front(), Some(Segment::FixLoop { .. })) {
                w.trace.pop_front();
            }
            self.library.draw(&families[0], &mut self.rng)
        };
        let w = self.workers.get_mut(&s).expect("a worker waits");
        w.wait = Wait::Nothing;
        if stream && !ended {
            // The loop starts now and the gate runs on; `stream_end` gathers what joined.
            w.stream = Some(Streaming {
                gate,
                base: trace::length(&base),
                lengthened: false,
                recorded: recorded_loop,
            });
            w.steps = base.into();
        } else {
            state.gate_reports.remove(&s);
            let factor = 1.0 + SEVERAL_FAMILIES * (families.len() as f64 - 1.0);
            w.steps = trace::scaled(&base, factor).into();
            w.fixed
                .extend(seen.iter().flat_map(|f| f.defects.iter().copied()));
            if !recorded_loop {
                w.trace.push_front(Segment::Gate(gate));
            }
        }
        self.advance(s, now, state, fx);
    }

    /// The end of a streamed loop's steps: lengthens it once for the families that joined, then
    /// takes every failure reported so far as fixed and goes on to the next gate.
    fn stream_end(&mut self, s: SessionId, now: SimTime, state: &mut State) {
        let w = self.workers.get_mut(&s).expect("a worker streams");
        let seen: Vec<_> = state
            .gate_reports
            .get(&s)
            .map(|r| r.failures.iter().filter(|f| f.at <= now).cloned().collect())
            .unwrap_or_default();
        let mut families: Vec<&str> = Vec::new();
        for f in &seen {
            if !families.contains(&f.family.as_str()) {
                families.push(&f.family);
            }
        }
        let stream = w.stream.as_mut().expect("checked by the caller");
        if !stream.lengthened && families.len() > 1 {
            stream.lengthened = true;
            let extra =
                stream.base.as_secs_f64() * SEVERAL_FAMILIES * (families.len() as f64 - 1.0);
            w.steps.push_back(Step::Think(Span::from_secs_f64(extra)));
            return;
        }
        let stream = w.stream.take().expect("checked by the caller");
        w.fixed
            .extend(seen.iter().flat_map(|f| f.defects.iter().copied()));
        state.gate_reports.remove(&s);
        if !stream.recorded {
            w.trace.push_front(Segment::Gate(stream.gate));
        }
    }

    /// Ends `s`'s claim.
    fn end(
        &mut self,
        s: SessionId,
        how: ClaimEnd,
        now: SimTime,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let Some(w) = self.workers.remove(&s) else {
            return;
        };
        state.sessions.remove(&s);
        state.gate_reports.remove(&s);
        let files = self
            .book
            .info(w.ticket)
            .map(|i| i.files.clone())
            .unwrap_or_default();
        if let Some(slot) = self
            .slots
            .get_mut(&w.machine)
            .and_then(|v| v.get_mut(w.slot))
        {
            slot.session = None;
            slot.last_files = files;
        }
        let status = match how {
            ClaimEnd::Landed => TicketStatus::Landed,
            ClaimEnd::Closed => TicketStatus::Closed,
            ClaimEnd::Released | ClaimEnd::Stopped => TicketStatus::Ready,
        };
        if let Some(t) = state.tickets.get_mut(&w.ticket) {
            t.status = status;
        }
        if how == ClaimEnd::Landed {
            self.book.landed(w.ticket);
        }
        if matches!(how, ClaimEnd::Landed | ClaimEnd::Closed) {
            for d in self.book.dependents(w.ticket) {
                self.book.refresh(d, now, state);
            }
        }
        fx.log(
            now,
            Logged::Released {
                ticket: w.ticket,
                session: s,
                how,
            },
        );
        self.dirty = true;
    }

    fn claim(
        &mut self,
        ticket: TicketId,
        machine: MachineId,
        slot: usize,
        now: SimTime,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let s = SessionId(self.next_session);
        self.next_session += 1;
        let trace = self.book.take(ticket);
        self.slots.entry(machine).or_default()[slot].session = Some(s);
        self.workers.insert(
            s,
            Worker {
                ticket,
                machine,
                slot,
                trace,
                steps: VecDeque::new(),
                wait: Wait::Nothing,
                gate: None,
                stream: None,
                fixed: Vec::new(),
            },
        );
        state.sessions.insert(
            s,
            SimSession {
                id: s,
                ticket,
                machine,
                started: now,
            },
        );
        if let Some(t) = state.tickets.get_mut(&ticket) {
            t.status = TicketStatus::Claimed(s);
        }
        fx.log(
            now,
            Logged::Claimed {
                ticket,
                session: s,
                machine,
            },
        );
        self.advance(s, now, state, fx);
    }

    /// Fills the pool to its floor and hands ready tickets to free slots, machine by machine.
    fn dispatch(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        self.dirty = false;
        let counts: Vec<u32> = self
            .seats
            .iter()
            .map(|seat| seat.slots(now, &state.scenario))
            .collect();
        self.book.supply(now, counts.iter().sum(), state);
        for (index, &count) in counts.iter().enumerate() {
            let id = self.seats[index].id;
            let slots = self.slots.entry(id).or_default();
            if slots.len() < count as usize {
                slots.resize(count as usize, Slot::default());
            }
            loop {
                let free: Vec<(usize, Vec<String>)> = self.slots[&id][..count as usize]
                    .iter()
                    .enumerate()
                    .filter(|(_, slot)| slot.session.is_none())
                    .map(|(i, slot)| (i, slot.last_files.clone()))
                    .collect();
                let offer = Offer {
                    book: &self.book,
                    state,
                    now,
                };
                let Some((ticket, slot)) = offer.next(&self.seats[index], &free) else {
                    break;
                };
                self.claim(ticket, id, slot, now, state, fx);
                // A claim that ends at once (an empty trace) frees its slot again.
                self.book.supply(now, counts.iter().sum(), state);
            }
        }
        if self.dirty {
            // Claims that ended at once leave work to hand out; their tickets have no trace
            // left, so this ends.
            self.dispatch(now, state, fx);
            return;
        }
        for (index, &count) in counts.iter().enumerate() {
            let id = self.seats[index].id;
            let busy = self.workers.values().filter(|w| w.machine == id).count() as u32;
            let row = (busy, count.saturating_sub(busy));
            if self.logged.get(&id) != Some(&row) {
                self.logged.insert(id, row);
                fx.log(
                    now,
                    Logged::WorkerState {
                        machine: id,
                        busy: row.0,
                        idle: row.1,
                    },
                );
            }
        }
    }
}

impl Part for Agents {
    fn handle(&mut self, now: SimTime, ev: &Event, state: &mut State, fx: &mut Effects) {
        let mut offer = false;
        if !self.primed {
            self.primed = true;
            self.book.prime(now, state, fx);
            offer = true;
        }
        match ev {
            Event::CommandDone(id) => {
                if let Some(s) = self.commands.remove(id) {
                    let waiting = self
                        .workers
                        .get(&s)
                        .is_some_and(|w| w.wait == Wait::Command(*id));
                    if waiting {
                        self.workers.get_mut(&s).expect("checked").wait = Wait::Nothing;
                        self.advance(s, now, state, fx);
                    }
                }
            }
            Event::AgentWake(s) => match self.workers.get(s).map(|w| w.wait) {
                Some(Wait::Think(until)) if until <= now => {
                    self.workers.get_mut(s).expect("checked").wait = Wait::Nothing;
                    self.advance(*s, now, state, fx);
                }
                Some(Wait::Gate) => self.gate_news(*s, now, state, fx),
                _ => {}
            },
            Event::TicketReady(t) => {
                self.book.arrived(*t, now, state);
                offer = true;
            }
            Event::UpkeepPass => {
                let held: Vec<SessionId> = self
                    .workers
                    .iter()
                    .filter(|(_, w)| w.wait == Wait::Freeze && state.landing_allowed(w.ticket))
                    .map(|(s, _)| *s)
                    .collect();
                for s in held {
                    self.workers.get_mut(&s).expect("listed").wait = Wait::Nothing;
                    self.advance(s, now, state, fx);
                }
                offer = true;
            }
            Event::ScenarioChange(_) => offer = true,
            _ => {}
        }
        if offer || self.dirty {
            self.dispatch(now, state, fx);
        }
    }
}
