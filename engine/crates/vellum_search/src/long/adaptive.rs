//! How the adaptive opponent ([`crate::ADAPTIVE`]) spends its thinking across a turn.
//!
//! The app's original opponent ([`crate::CHAMPION`]) gives every searched decision the whole
//! work the effort slider sets, `W` (30M engine steps by default). A recorded game showed the
//! cost: nine routine priority decisions in one main phase took 5.7 to 9.2 seconds each, and
//! eight of them ended in a pass. The adaptive opponent is the same family
//! ([`crate::APP_OPPONENT`]) with the same trees, anchor, paired check, guard and combat
//! planner. It only changes how much work, and how much time, each decision gets:
//!
//! - **Its own turn's plan.** The first empty-stack priority search in its own main phase gets
//!   all of `W` through the turn search, as the original opponent does. A decision answered
//!   without a search (one candidate, a trigger, a pass with its own spell on the stack) never
//!   uses up that opportunity, and neither does a priority decision before the first main
//!   phase, which is searched as a response so that an upkeep play is still found. Later plans
//!   in the same turn get up to `W / 5` and 1.5 s each, out of `W / 2` for the turn. After
//!   that, its own priority is searched as a response.
//! - **A mulligan** gets all of `W`, with no time limit.
//! - **A response** (priority with a spell on the stack, or in another player's turn, and an
//!   obvious follow-up choice of its own action) starts with a pilot search of up to `W / 50`
//!   and 150 ms. It stops there when the default answer and a settled leader agree, or when the
//!   default passes and nothing challenges it. It escalates on the same trees when the leader
//!   differs from the default, when a play other than passing leads without being settled, or
//!   when a challenger overtook the leader between the last two rounds. The escalated search
//!   ends at `W / 10` and 850 ms in all, pilot and paired check included.
//! - **A hard choice** (a combat declaration, or another choice that is not priority and not a
//!   follow-up) gets the escalated allowance from the start.
//!
//! Responses and hard choices share a credit each turn of `W / 4` and 2 s above a floor of
//! `W / 100` and 80 ms per decision, which every decision gets even with the credit spent, so
//! that a late answer to a new stack item is still searched. A decision's allowance is the
//! floor plus the credit left, capped at the class's maximum. What it spent above the floor
//! comes off the credit, the work and the time each on its own. The credit and the turn's plan
//! budget start again when a new turn begins (extra turns too), when a game starts, and when
//! the agent is asked a decision other than the one after its last (a resumed game, or an
//! undo). Nothing resets them at a step change or when the stack empties.
//!
//! The time limits are counted from when the agent is asked, on a clock that includes the
//! time the stage animated ([`crate::stop::Elapsed`]), because the human waits through that
//! too. A slower machine therefore runs fewer samples in the same time rather than making the
//! human wait longer. Built without a clock, the agent uses the same classes, allowances and
//! escalation with step limits only, so that a seed reproduces its moves on any machine: the
//! ladder plays it that way ([`crate::adaptive`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use vellum_engine::{Choice, Decision, DecisionKind, Layout, Observation, Opt, Seat, TurnStep};

use super::{AgentDecision, LongSearch, Tree, combat};
use crate::stop::{Clock, Deadline};

/// The share of `W` a response's pilot search may spend: `W / 50`.
const PILOT_SHARE: u64 = 50;
/// The time a response's pilot search may take.
const PILOT_TIME: Duration = Duration::from_millis(150);
/// The share of `W` an escalated response or a hard choice may spend in all: `W / 10`.
const HARD_SHARE: u64 = 10;
/// The time an escalated response or a hard choice may take in all, pilot and paired check
/// included, leaving headroom under a second for returning the move.
const HARD_TIME: Duration = Duration::from_millis(850);
/// The share of `W` a later plan in the agent's own turn may spend: `W / 5`.
const PLAN_SHARE: u64 = 5;
/// The time a later plan in the agent's own turn may take.
const PLAN_TIME: Duration = Duration::from_millis(1_500);
/// The share of `W` the later plans of one turn share: `W / 2`.
const PLANS_SHARE: u64 = 2;
/// The share of `W` responses and hard choices share each turn above their floors: `W / 4`.
const CREDIT_SHARE: u64 = 4;
/// The time responses and hard choices share each turn above their floors.
const CREDIT_TIME: Duration = Duration::from_secs(2);
/// The share of `W` every response and hard choice may spend whatever the credit: `W / 100`.
const FLOOR_SHARE: u64 = 100;
/// The time every response and hard choice may take whatever the credit.
const FLOOR_TIME: Duration = Duration::from_millis(80);

/// What kind of decision the adaptive opponent took a decision for, which sets its allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DecisionClass {
    /// Keep or mulligan, or play or draw: all of `W`, no time limit, nothing charged.
    Mulligan,
    /// The first searched empty-stack priority of its own turn from the main phase on: all of
    /// `W` through the turn search, no time limit.
    Plan,
    /// A later empty-stack priority of its own turn while the turn's plan budget lasts.
    Replan,
    /// A combat declaration or another substantive choice that is not priority.
    Hard,
    /// Priority with something to respond to, or in another player's turn, and obvious
    /// follow-up choices: a pilot search, escalated when it finds something.
    Response,
}

/// Why a response's pilot search went on to the escalated allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Escalation {
    /// The leader differs from the default answer.
    Disagrees,
    /// Another candidate overtook the leader between the pilot's last two rounds.
    Overtaken,
    /// A play other than passing (at priority), or the default (elsewhere), leads without
    /// being settled.
    Unsettled,
}

/// What ended an adaptive decision's search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ending {
    /// A response's pilot search found nothing to escalate for.
    Pilot,
    /// The search ended on its own: it settled, or spent its allowance of steps.
    Search,
    /// The time limit passed.
    Deadline,
    /// The pilot found something to escalate for, but the credit left no more work.
    Spent,
}

/// How the adaptive opponent spent one decision ([`crate::Search::adaptive`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdaptiveReport {
    pub class: DecisionClass,
    /// Why a response escalated; none for one that stopped after its pilot, or another class.
    pub escalation: Option<Escalation>,
    /// The engine steps the decision was allowed in all.
    pub allocated: u64,
    /// The time limit from when it was asked, in milliseconds; none without one.
    pub deadline_ms: Option<u64>,
    /// The response credit left for the rest of the turn after this decision, in steps.
    pub credit_work: u64,
    /// The response credit left in milliseconds; none without a clock.
    pub credit_ms: Option<u64>,
    pub stop: Ending,
}

/// The turn's budgets, kept by seat: what is left of each for the turn `key` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Account {
    /// The turns elapsed in the game and the active player when the account started.
    key: Option<(u16, Seat)>,
    /// Whether the turn's full plan has been searched.
    planned: bool,
    /// The work later plans of the turn may still share.
    plans: u64,
    /// The response credit's work and time.
    work: u64,
    time: Duration,
}

impl Account {
    fn fresh(key: Option<(u16, Seat)>, w: u64) -> Account {
        Account {
            key,
            planned: false,
            plans: w / PLANS_SHARE,
            work: w / CREDIT_SHARE,
            time: CREDIT_TIME,
        }
    }
}

/// What a response's pilot found: why it would escalate, if it would, and whether it did.
pub(super) type Pilot = (Option<Escalation>, bool);

/// What growing a decision's trees returns: [`LongSearch::grow`]'s iterations, work and
/// checked challenger, and what a pilot found, if one ran.
pub(super) type Grown = (u64, u64, Option<Choice>, Option<Pilot>);

/// One decision's allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Allowance {
    pub(super) class: DecisionClass,
    /// The engine steps the decision may spend in all.
    pub(super) work: u64,
    /// Its time limit; none for no limit, or no clock.
    time: Option<Duration>,
    /// A response's pilot search: its steps and time.
    pilot: u64,
    pilot_time: Option<Duration>,
}

/// The adaptive opponent's state beside its search ([`LongSearch::adaptive`]).
pub struct Adaptive {
    /// The clock its time limits count on; none for step limits only.
    clock: Option<Arc<dyn Clock>>,
    account: Account,
    /// The decision being answered.
    current: Option<Allowance>,
    /// What the decision's pilot found: why it escalated, and whether it did.
    pilot: Option<Pilot>,
    /// The leader after each of the pilot's last two rounds (`usize::MAX` for none), and
    /// whether the last round left it settled: recorded only while `recording`.
    recording: AtomicBool,
    leaders: [AtomicUsize; 2],
    settled: AtomicBool,
}

impl std::fmt::Debug for Adaptive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Adaptive")
            .field("clocked", &self.clock.is_some())
            .field("account", &self.account)
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

impl Adaptive {
    pub(super) fn new(clock: Option<Arc<dyn Clock>>) -> Adaptive {
        Adaptive {
            clock,
            account: Account::fresh(None, 0),
            current: None,
            pilot: None,
            recording: AtomicBool::new(false),
            leaders: [AtomicUsize::new(usize::MAX), AtomicUsize::new(usize::MAX)],
            settled: AtomicBool::new(false),
        }
    }

    /// The same clock and account, for the agent widened into another layout: widening the
    /// game is no new turn.
    pub(super) fn widened(&self) -> Adaptive {
        Adaptive {
            account: self.account,
            ..Adaptive::new(self.clock.clone())
        }
    }

    /// The allowance of a pilot search, while one is to run: a response's, at its tree search.
    pub(super) fn piloting(&self) -> Option<Allowance> {
        self.current
            .filter(|a| a.class == DecisionClass::Response && a.pilot < a.work)
    }

    /// Whether the decision may use the turn search: a plan, or an agent that is not adaptive.
    pub(super) fn plans(adaptive: Option<&Adaptive>) -> bool {
        adaptive
            .and_then(|a| a.current)
            .is_none_or(|a| matches!(a.class, DecisionClass::Plan | DecisionClass::Replan))
    }

    /// Notes the leader after one of the pilot's rounds, and whether it is settled.
    pub(super) fn round(&self, leader: usize, settled: bool) {
        if self.recording.load(Ordering::Relaxed) {
            let before = self.leaders[1].swap(leader, Ordering::Relaxed);
            self.leaders[0].store(before, Ordering::Relaxed);
            self.settled.store(settled, Ordering::Relaxed);
        }
    }

    pub(super) fn record_pilot(&mut self, found: Option<Pilot>) {
        self.pilot = found;
    }

    /// The allowance for decision `d` of the turn the account covers, with `w` the slider's
    /// work. `follow_up` says the agent kept trees from its last decision, which this one
    /// may continue: the targets or payment of a spell it chose.
    fn allow<L: Layout>(
        &self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        w: u64,
        follow_up: bool,
    ) -> Allowance {
        let clocked = self.clock.is_some();
        let turn = obs.turn();
        let own_empty =
            d.kind == DecisionKind::Priority && d.player == turn.active() && obs.stack().is_empty();
        let class = match d.kind {
            DecisionKind::KeepOrMulligan | DecisionKind::PlayOrDraw => DecisionClass::Mulligan,
            DecisionKind::Priority if own_empty && turn.step() >= TurnStep::PrecombatMain => {
                if !self.account.planned {
                    DecisionClass::Plan
                } else if self.account.plans >= (w / FLOOR_SHARE).max(1) {
                    DecisionClass::Replan
                } else {
                    DecisionClass::Response
                }
            }
            DecisionKind::Priority => DecisionClass::Response,
            kind if combat::handles(kind) => DecisionClass::Hard,
            _ if follow_up => DecisionClass::Response,
            _ => DecisionClass::Hard,
        };
        self.account.allow(class, w, clocked)
    }
}

impl Account {
    /// The allowance of a decision of `class` with what is left of the turn's budgets, `w`
    /// being the slider's work; with time limits only when `clocked`.
    fn allow(&self, class: DecisionClass, w: u64, clocked: bool) -> Allowance {
        let floor = (w / FLOOR_SHARE).max(1);
        let hard = (w / HARD_SHARE).max(1).min(floor.saturating_add(self.work));
        let hard_time = HARD_TIME.min(FLOOR_TIME + self.time);
        let timed = |t: Duration| clocked.then_some(t);
        let (work, time) = match class {
            DecisionClass::Mulligan | DecisionClass::Plan => (w.max(1), None),
            DecisionClass::Replan => ((w / PLAN_SHARE).min(self.plans).max(1), timed(PLAN_TIME)),
            DecisionClass::Hard | DecisionClass::Response => (hard, timed(hard_time)),
        };
        let (pilot, pilot_time) = if class == DecisionClass::Response {
            (
                (w / PILOT_SHARE).max(1).min(work),
                timed(PILOT_TIME.min(hard_time)),
            )
        } else {
            (work, time)
        };
        Allowance {
            class,
            work,
            time,
            pilot,
            pilot_time,
        }
    }

    /// Takes what decision `allowance` spent, `work` steps in `elapsed`, off the turn's
    /// budgets, `w` being the slider's work.
    fn charge(&mut self, allowance: Allowance, work: u64, elapsed: Option<Duration>, w: u64) {
        match allowance.class {
            DecisionClass::Mulligan => {}
            DecisionClass::Plan => self.planned = true,
            DecisionClass::Replan => self.plans = self.plans.saturating_sub(work),
            DecisionClass::Hard | DecisionClass::Response => {
                let floor = (w / FLOOR_SHARE).max(1);
                self.work = self.work.saturating_sub(work.saturating_sub(floor));
                if let Some(elapsed) = elapsed {
                    self.time = self.time.saturating_sub(elapsed.saturating_sub(FLOOR_TIME));
                }
            }
        }
    }
}

impl<L: Layout> LongSearch<L> {
    /// The adaptive opponent's answer to `d`: the long search's, with the work and time limit
    /// [`Adaptive`] allows it, charged to the turn's budgets.
    pub(super) fn choose_adaptive(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        at: AgentDecision,
    ) -> Choice {
        let w = self.settings.work;
        let follow_up = self.kept.is_some() && at == self.decision;
        let key = Some((obs.shown().elapsed_turns(), obs.turn().active()));
        let jumped = at != self.decision;
        let Some(adaptive) = self.adaptive.as_mut() else {
            return self.choose_traced(obs, d, at, None);
        };
        // The origin of every time limit of the decision, read before anything is set up.
        let origin = adaptive
            .clock
            .as_ref()
            .map(|clock| (Arc::clone(clock), clock.now()));
        if jumped || adaptive.account.key != key {
            adaptive.account = Account::fresh(key, w);
        }
        let allowance = adaptive.allow(obs, d, w, follow_up);
        adaptive.current = Some(allowance);
        adaptive.pilot = None;
        let deadline = origin.as_ref().and_then(|(clock, start)| {
            allowance
                .time
                .map(|limit| Deadline::since(Arc::clone(clock), *start, limit))
        });
        self.settings.work = allowance.work;
        let (choice, expired) = crate::stop::while_timed(deadline, || {
            let choice = self.choose_traced(obs, d, at, None);
            (choice, crate::stop::expired())
        });
        self.settings.work = w;
        let elapsed = origin.map(|(clock, start)| clock.since(start));
        let adaptive = self.adaptive.as_mut().expect("the agent is adaptive");
        adaptive.current = None;
        let pilot = adaptive.pilot.take();
        if let Some(search) = self.last.as_mut() {
            adaptive.account.charge(allowance, search.work, elapsed, w);
            let stop = match pilot {
                _ if expired => Ending::Deadline,
                Some((None, _)) => Ending::Pilot,
                Some((Some(_), false)) => Ending::Spent,
                _ => Ending::Search,
            };
            let ms = |t: Duration| u64::try_from(t.as_millis()).unwrap_or(u64::MAX);
            search.adaptive = Some(AdaptiveReport {
                class: allowance.class,
                escalation: pilot.and_then(|(why, _)| why),
                allocated: allowance.work,
                deadline_ms: allowance.time.map(ms),
                credit_work: adaptive.account.work,
                credit_ms: adaptive.clock.as_ref().map(|_| ms(adaptive.account.time)),
                stop,
            });
        }
        choice
    }

    /// Grows `trees` for decision `d`: a response's pilot and its escalation for the adaptive
    /// opponent ([`LongSearch::grow_piloted`]), and otherwise [`LongSearch::grow`]. Returns
    /// what `grow` returns and, after a pilot, what it found.
    pub(super) fn grow_decision(
        &self,
        trees: &mut [Tree<L>],
        anchor: Option<Choice>,
        guards: impl Fn(Choice) -> bool,
        d: &Decision<L>,
    ) -> Grown {
        if let Some(allowance) = self.adaptive.as_ref().and_then(Adaptive::piloting) {
            let (i, w, c, found) = self.grow_piloted(trees, anchor, guards, d, allowance);
            (i, w, c, Some(found))
        } else {
            let (i, w, c) = self.grow(trees, anchor, guards);
            (i, w, c, None)
        }
    }

    /// A response's search on `trees`: the pilot, and the escalated search on the same trees
    /// when the pilot finds a reason ([`Escalation`]). Returns what [`LongSearch::grow`]
    /// returns, summed over both, and what the pilot found.
    pub(super) fn grow_piloted(
        &self,
        trees: &mut [Tree<L>],
        anchor: Option<Choice>,
        guards: impl Fn(Choice) -> bool,
        d: &Decision<L>,
        allowance: Allowance,
    ) -> (u64, u64, Option<Choice>, Pilot) {
        let adaptive = self.adaptive.as_ref().expect("the agent is adaptive");
        for leader in &adaptive.leaders {
            leader.store(usize::MAX, Ordering::Relaxed);
        }
        adaptive.settled.store(false, Ordering::Relaxed);
        adaptive.recording.store(true, Ordering::Relaxed);
        let mut pilot = || self.grow_with(allowance.pilot, trees, anchor, &guards);
        let (iterations, work, checked) = match allowance.pilot_time {
            Some(limit) => crate::stop::at_most(limit, pilot),
            None => pilot(),
        };
        adaptive.recording.store(false, Ordering::Relaxed);
        let leader = self.pick(trees);
        let [before, last] = adaptive
            .leaders
            .each_ref()
            .map(|l| l.load(Ordering::Relaxed));
        let quiet = if d.kind == DecisionKind::Priority {
            d.candidates.option(Choice(leader as u16)) == Some(Opt::Pass)
        } else {
            anchor.is_none_or(|g| usize::from(g.index()) == leader)
        };
        let why = if anchor.is_some_and(|g| usize::from(g.index()) != leader) {
            Some(Escalation::Disagrees)
        } else if before != usize::MAX && before != last {
            Some(Escalation::Overtaken)
        } else if !quiet && !adaptive.settled.load(Ordering::Relaxed) {
            Some(Escalation::Unsettled)
        } else {
            None
        };
        if why.is_none() || allowance.work <= allowance.pilot || crate::stop::requested() {
            return (iterations, work, checked, (why, false));
        }
        let (more, spent, checked) = self.grow_with(allowance.work, trees, anchor, &guards);
        (iterations + more, work + spent, checked, (why, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u64 = 30_000_000;
    const MS: Duration = Duration::from_millis(1);

    fn turn() -> Account {
        Account::fresh(Some((9, Seat::P1)), W)
    }

    /// A response starts with a pilot of `W / 50` and 150 ms and may escalate to `W / 10` and
    /// 850 ms; a hard choice gets the escalated allowance at once; plans get all of `W`, and
    /// later ones `W / 5` and 1.5 s. Without a clock no allowance has a time limit.
    #[test]
    fn each_class_gets_its_allowance() {
        let a = turn().allow(DecisionClass::Response, W, true);
        assert_eq!((a.pilot, a.pilot_time), (600_000, Some(150 * MS)));
        assert_eq!((a.work, a.time), (3_000_000, Some(850 * MS)));
        let a = turn().allow(DecisionClass::Hard, W, true);
        assert_eq!(
            (a.pilot, a.work, a.time),
            (3_000_000, 3_000_000, Some(850 * MS))
        );
        let a = turn().allow(DecisionClass::Plan, W, true);
        assert_eq!((a.work, a.time), (W, None));
        let a = turn().allow(DecisionClass::Replan, W, true);
        assert_eq!((a.work, a.time), (6_000_000, Some(1_500 * MS)));
        let a = turn().allow(DecisionClass::Response, W, false);
        assert_eq!((a.pilot_time, a.time), (None, None));
    }

    /// Responses share `W / 4` and 2 s a turn above a floor of `W / 100` and 80 ms each. Once
    /// the credit is spent every response still gets the floor, which a late answer is
    /// searched with, and the work and the time are charged each on its own.
    #[test]
    fn responses_share_a_credit_above_their_floor() {
        let mut account = turn();
        let full = account.allow(DecisionClass::Response, W, true);
        let mut charged = 0;
        for _ in 0..9 {
            let a = account.allow(DecisionClass::Response, W, true);
            assert!(a.work <= full.work && a.work >= W / 100, "{a:?}");
            assert!(a.pilot <= a.work && a.time.is_some_and(|t| t <= 850 * MS));
            account.charge(a, a.work, Some(400 * MS), W);
            charged += a.work - W / 100;
        }
        assert_eq!(
            charged,
            W / 4,
            "the credit bounds what nine responses spend"
        );
        assert_eq!((account.work, account.time), (0, Duration::ZERO));
        let late = account.allow(DecisionClass::Response, W, true);
        assert_eq!((late.pilot, late.work), (W / 100, W / 100));
        assert_eq!(late.time, Some(80 * MS));
        // A cheap answer charges nothing below its floor.
        let mut account = turn();
        account.charge(full, W / 200, Some(10 * MS), W);
        assert_eq!((account.work, account.time), (W / 4, 2_000 * MS));
    }

    /// The first plan spends the turn's full search; later plans share `W / 2`, and once that
    /// is spent the turn's own priority is searched as a response. A new turn starts again.
    #[test]
    fn plans_share_half_the_work_after_the_first() {
        let mut account = turn();
        let first = account.allow(DecisionClass::Plan, W, true);
        account.charge(first, W, None, W);
        assert!(account.planned);
        let mut spent = 0;
        while account.plans >= W / 100 {
            let a = account.allow(DecisionClass::Replan, W, true);
            assert!(a.work <= W / 5);
            account.charge(a, a.work, Some(1_500 * MS), W);
            spent += a.work;
        }
        assert!(spent <= W / 2);
        assert_eq!(
            account.work,
            W / 4,
            "plans do not touch the response credit"
        );
        assert_eq!(Account::fresh(Some((10, Seat::P0)), W), {
            let mut next = Account::fresh(None, W);
            next.key = Some((10, Seat::P0));
            next
        });
    }
}
