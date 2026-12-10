//! The combat planner: each attack or block it weighs is played out to the end of
//! combat on an engine copy of a determinization of its observation, both players passing
//! priority, and the position it leaves is scored. In our attacks the defender blocks as we
//! would ourselves, by this same planner one level deep; everything else, such as damage
//! assignment, is the rollout policy's. The plans weighed are small: one attacker or two at
//! the player or a planeswalker, just enough power at each planeswalker, every safe attacker,
//! and every attacker at the player (the lethal check); one blocker or two, and the cheapest
//! chump blocks that keep us alive. The best is declared through, and the next declaration
//! weighs again. The engine offers interchangeable creatures as one option (§7.2), so a
//! plan's creature stands for any of its kind.

use vellum_engine::card::Types;
use vellum_engine::layout::Queue;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    AdvanceUntil, Candidates, Choice, Decision, DecisionKind, GameTable, Observation, Opt, Outcome,
    Scratch, Seat, Slot, State, Step, apply, next, next_within, rederive,
};
use vellum_engine::{Large, LargeSlot, Layout, Relayout, Small};

use std::marker::PhantomData;

mod banding;
mod declare;
mod swing;
mod walker;

use declare::{attacking, can_block, declare, follow_up, offered, option};
use swing::{clock_damage, life, swing_back};

use crate::AgentDecision;
use crate::rollout::{Inline, Policy, RolloutPolicy};

/// The decisions that can be answered by a combat plan.
pub(super) fn handles(kind: DecisionKind) -> bool {
    matches!(
        kind,
        DecisionKind::Attacker
            | DecisionKind::AttackTarget
            | DecisionKind::Blocker
            | DecisionKind::BlockTarget
    )
}

/// Adjustments an agent can make to the planner's general combat judgment.
pub(super) trait Judgments<L: Layout> {
    fn hold_back(_t: &GameTable, _s: &State<L>, _slot: L::Slot) -> bool {
        false
    }

    fn life(_t: &GameTable, s: &State<L>, player: Seat) -> i64 {
        vellum_engine::Number::to_i64(s.player(player).life())
    }

    fn tapped_risk(_t: &GameTable, _s: &State<L>, _me: Seat, _policy: &Policy<'_, L>) -> i32 {
        0
    }
}

pub(super) struct General;

impl<L: Layout> Judgments<L> for General {}

/// A win or a loss, far beyond any position's score.
const DECIDED: i32 = 100_000;

/// How much worse being dead on board to the opponent's next attack is than any trade.
const DEAD_ON_BOARD: i32 = 2_000;

/// What a planned attacker attacks: a defending player or a planeswalker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aim<L: Layout = Small> {
    Player(Seat),
    Walker(L::Slot),
}

impl<L: Layout> Aim<L> {
    /// The same aim in [`Large`], by the same slot.
    fn widen(self) -> Aim<Large>
    where
        L: Layout<Slot = Slot>,
    {
        match self {
            Aim::Player(p) => Aim::Player(p),
            Aim::Walker(w) => Aim::Walker(LargeSlot::from(w)),
        }
    }
}

/// One declaration to make in a simulation, at our next combat decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Declare<L: Layout = Small> {
    /// Attack with a creature.
    Attack(L::Slot, Aim<L>),
    /// Attack with an entire stacked or interchangeable group.
    AttackAll(L::Slot, Aim<L>),
    /// Start (`slot == first`) or join (`slot != first`) an attacking band.
    Band {
        slot: L::Slot,
        first: L::Slot,
        target: Aim<L>,
    },
    /// Block an attacker with a creature.
    Block(L::Slot, L::Slot),
    /// Attack with every creature still able to.
    Every(Aim<L>),
}

/// The declarations chosen for this combat, followed through its decisions so that the
/// attackers of one plan attack the same planeswalker and blockers of one plan block
/// together: the ones still to declare, and the follow-up answer for the one declared last.
#[derive(Clone, Debug, Default)]
pub(super) struct Plan<L: Layout = Small> {
    turn: u16,
    rest: Vec<Declare<L>>,
    follow_up: Option<Opt<L>>,
}

impl<L: Layout> Plan<L> {
    /// Plans from one world dealt from the player's observation. Its stream is separate
    /// from the worlds planted for search.
    pub(super) fn choose(
        &mut self,
        table: &GameTable,
        policy: &RolloutPolicy,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        seed: u64,
        at: AgentDecision,
    ) -> Choice {
        let mut rng = SplitMix64::new(seed ^ !u64::from(at.0));
        let start = obs.determinize(table, &mut rng);
        Sim::<_, General>::new(table, policy, &mut Scratch::unchecked(), d.player, self)
            .choose(&start, d)
    }

    pub(super) fn is_pending(&self, turn: u16) -> bool {
        self.turn == turn && (!self.rest.is_empty() || self.follow_up.is_some())
    }
}

impl Plan<Small> {
    /// The same plan in [`Large`], by the same slots.
    pub(super) fn widen(&self) -> Plan<Large> {
        let slot = |s: Slot| LargeSlot::from(s);
        Plan {
            turn: self.turn,
            rest: self
                .rest
                .iter()
                .map(|&d| match d {
                    Declare::Attack(a, p) => Declare::Attack(slot(a), p.widen()),
                    Declare::AttackAll(a, p) => Declare::AttackAll(slot(a), p.widen()),
                    Declare::Band {
                        slot: a,
                        first,
                        target,
                    } => Declare::Band {
                        slot: slot(a),
                        first: slot(first),
                        target: target.widen(),
                    },
                    Declare::Block(b, a) => Declare::Block(slot(b), slot(a)),
                    Declare::Every(p) => Declare::Every(p.widen()),
                })
                .collect(),
            follow_up: self.follow_up.map(|o| o.relayout()),
        }
    }
}

/// The combat simulator for one decision of `me`'s.
pub(super) struct Sim<'a, L: Layout, J> {
    t: &'a GameTable,
    policy: &'a RolloutPolicy,
    x: &'a mut Scratch<L>,
    me: Seat,
    /// The opponent whose life the score weighs against ours: the one the plan being weighed
    /// attacks most, or else the one who threatens most ([`crate::threat::leader`]).
    foe: Seat,
    plan: &'a mut Plan<L>,
    /// Whether this simulates the other side's blocks inside one of our attacks, so that
    /// its own simulations leave the attacker's choices to the rollout policy.
    nested: bool,
    work_limit: Option<u64>,
    judgments: PhantomData<J>,
}

impl<'a, L: Layout, J: Judgments<L>> Sim<'a, L, J> {
    pub(super) fn new(
        t: &'a GameTable,
        policy: &'a RolloutPolicy,
        x: &'a mut Scratch<L>,
        me: Seat,
        plan: &'a mut Plan<L>,
    ) -> Self {
        Self {
            t,
            policy,
            x,
            me,
            foe: me,
            plan,
            nested: false,
            work_limit: None,
            judgments: PhantomData,
        }
    }

    /// The answer to a combat decision in the determinized position `start`.
    pub fn choose(&mut self, start: &State<L>, d: &Decision<L>) -> Choice {
        self.plan_choice(start, d).expect("unbounded combat")
    }

    /// Returns a choice only after weighing complete combat lines. A nested
    /// simulation shares the same scratch allowance and can abandon its line.
    pub(super) fn choose_within(
        &mut self,
        start: &State<L>,
        d: &Decision<L>,
        work_limit: u64,
    ) -> Option<Choice> {
        self.work_limit = Some(work_limit);
        self.plan_choice(start, d)
    }

    fn room(&self, work: u64) -> bool {
        self.work_limit
            .is_none_or(|limit| limit.saturating_sub(self.x.counts.decision_work()) >= work)
    }

    fn plan_choice(&mut self, start: &State<L>, d: &Decision<L>) -> Option<Choice> {
        let turn = start.turn().number();
        if self.plan.turn != turn {
            *self.plan = Plan {
                turn,
                ..Plan::default()
            };
        }
        match d.kind {
            DecisionKind::AttackTarget | DecisionKind::BlockTarget => {
                if let Some(c) = self.plan.follow_up.take().and_then(|o| option(d, o)) {
                    return Some(c);
                }
                self.follow_up(start, d)
            }
            DecisionKind::Attacker | DecisionKind::Blocker => {
                // The plan's next declaration, while it is still legal.
                if let Some(&next) = self.plan.rest.first()
                    && let Some(c) = declare(start, d, next)
                {
                    if !matches!(next, Declare::Every(_)) {
                        self.plan.rest.remove(0);
                    }
                    self.plan.follow_up = Some(follow_up(next));
                    return Some(c);
                }
                let plans = if d.kind == DecisionKind::Attacker {
                    self.attack_plans(start, d)
                } else {
                    self.block_plans(start, d)
                };
                let mut top: (&[Declare<L>], i32) = (&[], self.weigh(start, d, &[], None)?);
                for p in &plans {
                    let score = self.weigh(start, d, p, None)?;
                    // Every attacker, the unsafe ones too, is the lethal check only.
                    if matches!(p.first(), Some(Declare::Every(_))) && score < DECIDED {
                        continue;
                    }
                    // Of the lines that win, the one with the most attackers: the most robust
                    // against what the simulation does not see.
                    if score >= DECIDED && top.1 >= DECIDED && p.len() > top.0.len() {
                        top = (p, score);
                    }
                    if score >= DECIDED && matches!(p.first(), Some(Declare::Every(_))) {
                        top = (p, score);
                        break;
                    }
                    if score > top.1 {
                        top = (p, score);
                    }
                }
                // When every line loses, block what we can all the same: the opponent may
                // still misplay.
                if top.1 <= -DECIDED
                    && d.kind == DecisionKind::Blocker
                    && let Some(chumps) = plans.last()
                {
                    top.0 = chumps;
                }
                let Some((&first, rest)) = top.0.split_first() else {
                    return Some(option(d, Opt::Done).unwrap_or(Choice(0)));
                };
                self.plan.rest = if matches!(first, Declare::Every(_)) {
                    top.0.to_vec()
                } else {
                    rest.to_vec()
                };
                self.plan.follow_up = Some(follow_up(first));
                Some(declare(start, d, first).unwrap_or(Choice(0)))
            }
            _ => Some(Choice(0)),
        }
    }

    /// The attacks worth weighing: each attacker alone and each pair together, at a player
    /// or a planeswalker, and every attacker at the player, the lethal check. With several
    /// defending players, the players weighed are the one the attackers could kill and the
    /// one who threatens most, and the all-in plans attack the first of them
    /// ([`Self::defenders`]).
    fn attack_plans(&self, start: &State<L>, d: &Decision<L>) -> Vec<Vec<Declare<L>>> {
        // A creature without power deals nothing.
        let attackers = offered(start, d, |o| match o {
            Opt::Attack { slot, band: None } | Opt::AttackAll(slot)
                if { start.derived(slot).power } > <L::Pt as vellum_engine::Number>::ZERO =>
            {
                Some(slot)
            }
            _ => None,
        });
        let attack_all = offered(start, d, |o| match o {
            Opt::AttackAll(slot)
                if { start.derived(slot).power } > <L::Pt as vellum_engine::Number>::ZERO =>
            {
                Some(slot)
            }
            _ => None,
        });
        // A creature an untapped blocker would kill for nothing attacks only all in,
        // as does a creature the agent judges more valuable held back.
        let all_in = !attackers.is_empty();
        let attackers: Vec<L::Slot> = attackers
            .into_iter()
            .filter(|&a| !self.dies_for_nothing(start, a) && !J::hold_back(self.t, start, a))
            .collect();
        let mut plans = Vec::new();
        let defenders = self.defenders(start, &attackers);
        let Some(&focus) = defenders.first() else {
            return plans;
        };
        for &target in &defenders {
            for (i, &a) in attackers.iter().enumerate() {
                plans.push(vec![Declare::Attack(a, target)]);
                if start.multiplicity(a) > 1 && attack_all.contains(&a) {
                    plans.push(vec![Declare::AttackAll(a, target)]);
                }
                for &b in &attackers[i + 1..] {
                    plans.push(vec![Declare::Attack(a, target), Declare::Attack(b, target)]);
                }
            }
        }
        if all_in {
            plans.push(vec![Declare::Every(focus)]);
        }
        if attackers.len() > 2 {
            plans.push(
                attackers
                    .iter()
                    .map(|&a| Declare::Attack(a, focus))
                    .collect(),
            );
        }
        if !attackers.is_empty() {
            let kills = self.walker_kills(start, &attackers);
            if !kills.is_empty() {
                // The rest of the safe attackers at the player.
                let mut all = kills.clone();
                all.extend(
                    attackers
                        .iter()
                        .filter(|&&a| {
                            !kills.iter().any(|k| {
                                matches!(
                                    k,
                                    Declare::Attack(b, _) | Declare::AttackAll(b, _) if *b == a
                                )
                            })
                        })
                        .map(|&a| Declare::Attack(a, focus)),
                );
                plans.push(kills);
                plans.push(all);
            }
        }
        banding::append_plans(start, d, focus, &mut plans);
        plans
    }

    /// Whether an untapped creature of the opponent's could block `attacker`, kill it and
    /// survive.
    fn dies_for_nothing(&self, s: &State<L>, attacker: L::Slot) -> bool {
        use vellum_engine::Number as _;
        let left =
            |slot: L::Slot| s.derived(slot).toughness.to_i64() - s.object(slot).damage().to_i64();
        s.battlefield().iter().any(|&b| {
            s.controller(b) != self.me
                && s.derived(b).types.intersects(Types::CREATURE)
                && !s.object(b).is_tapped()
                && can_block(s, b, attacker)
                && s.derived(b).power.to_i64() >= left(attacker)
                && s.derived(attacker).power.to_i64() < left(b)
        })
    }

    /// Just enough power at each of the opponent's planeswalkers to kill it, the most
    /// valuable first: the weakest attacker that kills it alone, or the strongest together.
    fn walker_kills(&self, s: &State<L>, attackers: &[L::Slot]) -> Vec<Declare<L>> {
        use vellum_engine::Number as _;
        let p = self
            .policy
            .view(self.t, Observation::new(s, self.me), self.me, true);
        let mut walkers: Vec<L::Slot> = (self.defenders(s, attackers).into_iter())
            .filter_map(|aim| match aim {
                Aim::Walker(w) => Some(w),
                Aim::Player(_) => None,
            })
            .collect();
        walkers.sort_by_key(|&w| -p.value(w));
        let power = |a: L::Slot| s.derived(a).power.to_i64().max(0);
        let stack_power = |a: L::Slot| {
            let mult = i64::try_from(s.multiplicity(a)).unwrap_or(i64::MAX);
            power(a).saturating_mul(mult)
        };
        let mut free = attackers.to_vec();
        free.sort_by_key(|&a| stack_power(a));
        let mut plan = Vec::new();
        for w in walkers {
            let loyalty = s.object(w).counters().loyalty.to_i64();
            if let Some(i) = free.iter().position(|&a| power(a) >= loyalty) {
                plan.push(Declare::Attack(free.remove(i), Aim::Walker(w)));
                continue;
            }
            if let Some(i) = free.iter().position(|&a| stack_power(a) >= loyalty) {
                plan.push(Declare::AttackAll(free.remove(i), Aim::Walker(w)));
                continue;
            }
            let total: i64 = free
                .iter()
                .map(|&a| stack_power(a))
                .fold(0i64, i64::saturating_add);
            if total < loyalty {
                continue;
            }
            let mut dealt: i64 = 0;
            while dealt < loyalty
                && let Some(a) = free.pop()
            {
                dealt = dealt.saturating_add(stack_power(a));
                if s.multiplicity(a) > 1 {
                    plan.push(Declare::AttackAll(a, Aim::Walker(w)));
                } else {
                    plan.push(Declare::Attack(a, Aim::Walker(w)));
                }
            }
        }
        plan
    }

    /// The blocks worth weighing: each blocker on each attacker it could block, two blockers
    /// on one attacker or on two, and the cheapest chump blocks that keep us alive.
    fn block_plans(&self, start: &State<L>, d: &Decision<L>) -> Vec<Vec<Declare<L>>> {
        let blockers = offered(start, d, |o| match o {
            Opt::Block(slot) => Some(slot),
            _ => None,
        });
        let attackers = attacking(start, self.me);
        let pairs: Vec<(L::Slot, L::Slot)> = blockers
            .iter()
            .flat_map(|&b| attackers.iter().map(move |&a| (b, a)))
            .filter(|&(b, a)| can_block(start, b, a))
            .collect();
        let mut plans: Vec<Vec<Declare<L>>> = pairs
            .iter()
            .map(|&(b, a)| vec![Declare::Block(b, a)])
            .collect();
        for (i, &(b, a)) in pairs.iter().enumerate() {
            for &(c, e) in &pairs[i + 1..] {
                // Two attackers each blocked, only when there are few enough to weigh.
                if c != b && (a == e || pairs.len() <= 12) {
                    plans.push(vec![Declare::Block(b, a), Declare::Block(c, e)]);
                }
            }
        }
        plans.push(self.chumps(start, &blockers, &attackers));
        plans
    }

    /// Chump blocks, the cheapest blocker in front of the strongest attacker it can block,
    /// until what gets through no longer kills us.
    fn chumps(&self, s: &State<L>, blockers: &[L::Slot], attackers: &[L::Slot]) -> Vec<Declare<L>> {
        use vellum_engine::Number as _;
        const MAX_CHUMPS: usize = 32;
        let p = self
            .policy
            .view(self.t, Observation::new(s, self.me), self.me, true);
        let power = |a: L::Slot| s.derived(a).power.to_i64().max(0);
        let mut attackers = attackers.to_vec();
        attackers.sort_by_key(|&a| std::cmp::Reverse(power(a)));
        let mut free: Vec<(L::Slot, u64)> =
            blockers.iter().map(|&b| (b, s.multiplicity(b))).collect();
        free.sort_by_key(|&(b, _)| p.value(b));
        let mut through: i64 = attackers
            .iter()
            .map(|&a| {
                let mult = i64::try_from(s.multiplicity(a)).unwrap_or(i64::MAX);
                power(a).saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add);
        let life = s.player(self.me).life().to_i64();
        let mut plan = Vec::new();
        for a in attackers {
            let mut atk_count = s.multiplicity(a);
            while through >= life && atk_count > 0 && plan.len() < MAX_CHUMPS {
                let Some(i) = free.iter().position(|&(b, _)| can_block(s, b, a)) else {
                    break;
                };
                let b = free[i].0;
                plan.push(Declare::Block(b, a));
                through = through.saturating_sub(power(a));
                atk_count -= 1;
                free[i].1 -= 1;
                if free[i].1 == 0 {
                    free.remove(i);
                }
            }
            if through < life || plan.len() >= MAX_CHUMPS {
                break;
            }
        }
        plan
    }

    /// What the creature just declared attacks, or blocks, with no plan to follow.
    fn follow_up(&mut self, start: &State<L>, d: &Decision<L>) -> Option<Choice> {
        let candidates: Vec<Opt<L>> = match &d.candidates {
            Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
                d.candidates.options().collect()
            }
            Candidates::Objects(_) => d.object_candidates().map(Opt::Object).collect(),
        };
        let mut top = (0, i32::MIN);
        for (i, &o) in candidates.iter().enumerate() {
            let score = self.weigh(start, d, &[], Some(o))?;
            if score > top.1 {
                top = (i, score);
            }
        }
        Some(Choice(top.0 as u16))
    }

    /// What an attacker could attack: the players weighed, then each planeswalker a defending
    /// player controls. With one defending player, that player. With several, the first in
    /// turn order whose life `attackers` deal all together, if any, then the one who threatens
    /// most ([`crate::threat::leader`]), if that is another.
    fn defenders(&self, s: &State<L>, attackers: &[L::Slot]) -> Vec<Aim<L>> {
        let defending = s.defending_players();
        let mut out = match defending.sole() {
            Some(only) => vec![Aim::Player(only)],
            None => self.several_defenders(s, attackers),
        };
        out.extend(
            s.battlefield()
                .iter()
                .copied()
                .filter(|&w| {
                    s.controller(w) != self.me
                        && defending.contains(s.controller(w))
                        && s.derived(w).types.intersects(Types::PLANESWALKER)
                })
                .map(Aim::Walker),
        );
        out
    }

    /// The players [`Self::defenders`] weighs when there are several defending players.
    #[cold]
    #[inline(never)]
    fn several_defenders(&self, s: &State<L>, attackers: &[L::Slot]) -> Vec<Aim<L>> {
        use vellum_engine::Number as _;
        let power: i64 = attackers
            .iter()
            .map(|&a| {
                let mult = i64::try_from(s.multiplicity(a)).unwrap_or(i64::MAX);
                s.derived(a).power.to_i64().max(0).saturating_mul(mult)
            })
            .fold(0i64, i64::saturating_add);
        let leader = self.leader(s, self.me);
        let lethal = s
            .players_in_turn_order(s.defending_players())
            .find(|&p| s.player(p).life().to_i64() <= power);
        match lethal {
            Some(p) if p != leader => vec![Aim::Player(p), Aim::Player(leader)],
            _ => vec![Aim::Player(leader)],
        }
    }

    /// The opponent of `who` who threatens most in `s` ([`crate::threat::leader`]).
    fn leader(&self, s: &State<L>, who: Seat) -> Seat {
        self.policy
            .view(self.t, Observation::new(s, who), who, true)
            .leader()
    }

    /// The opponent whose life the score of `plan` weighs ([`Sim::foe`]): the player its
    /// attackers attack most, or what `pending` attacks, or else the one who threatens most.
    fn foe_of(&self, s: &State<L>, plan: &[Declare<L>], pending: Option<Opt<L>>) -> Seat {
        if let Some(only) = s.opponents_of(self.me).sole() {
            return only;
        }
        self.foe_of_several(s, plan, pending)
    }

    #[cold]
    #[inline(never)]
    fn foe_of_several(&self, s: &State<L>, plan: &[Declare<L>], pending: Option<Opt<L>>) -> Seat {
        let mut counts = [0usize; Seat::MAX];
        let mut count = |p: Seat| counts[p.index()] += 1;
        for d in plan {
            match *d {
                Declare::Attack(_, aim)
                | Declare::AttackAll(_, aim)
                | Declare::Band { target: aim, .. }
                | Declare::Every(aim) => match aim {
                    Aim::Player(p) => count(p),
                    Aim::Walker(w) => count(s.controller(w)),
                },
                Declare::Block(..) => {}
            }
        }
        match pending {
            Some(Opt::AttackPlayer(p)) => count(p),
            Some(Opt::Defender(Some(w))) => count(s.controller(w)),
            _ => {}
        }
        // The most attacked, the first in turn order of a tie.
        let opponents = s.opponents_of(self.me);
        let mut best: Option<(Seat, usize)> = None;
        for p in s.players_in_turn_order_from(self.me, opponents) {
            let n = counts[p.index()];
            if n > 0 && best.is_none_or(|(_, m)| n > m) {
                best = Some((p, n));
            }
        }
        best.map_or_else(|| self.leader(s, self.me), |(p, _)| p)
    }

    /// The score of declaring `plan` at decision `d`, with `pending` answering the
    /// follow-up question: for our attack, mostly the worse of the defender blocking as
    /// planned and not blocking at all, so that an attack is not made on a block the
    /// defender need not make (one that leaves us dead on board if it does not come), and a
    /// quarter of what the better one adds, so that of two lines alike when blocked, the one
    /// that gains more unblocked is taken; when either decides the game, the worse alone.
    fn weigh(
        &mut self,
        start: &State<L>,
        d: &Decision<L>,
        plan: &[Declare<L>],
        pending: Option<Opt<L>>,
    ) -> Option<i32> {
        self.foe = self.foe_of(start, plan, pending);
        let planned = self.run(start, plan, pending, true)?;
        let ours = matches!(d.kind, DecisionKind::Attacker | DecisionKind::AttackTarget);
        if !ours || self.nested || planned >= DECIDED {
            return Some(planned);
        }
        let free = self.run(start, plan, pending, false)?;
        let (lo, hi) = (planned.min(free), planned.max(free));
        Some(if hi >= DECIDED || lo <= -DECIDED {
            lo
        } else {
            lo + (hi - lo) / 4
        })
    }

    /// Plays combat on from `start` with our next declarations `plan`, then stopping, and
    /// scores where it ends. `pending` answers the follow-up question of a declaration
    /// already made: what a declared attacker attacks, or what a declared blocker blocks.
    /// The opponent blocks as planned with `blocks`, else not at all.
    fn run(
        &mut self,
        start: &State<L>,
        plan: &[Declare<L>],
        mut pending: Option<Opt<L>>,
        blocks: bool,
    ) -> Option<i32> {
        if !self.room(1) {
            return None;
        }
        let mut s = start.clone();
        self.x.counts.copied();
        let combat = s.combat_position();
        let mut inline = Inline {
            policy: self.policy,
            t: self.t,
        };
        let mut plan = plan.iter().copied().peekable();
        // The opponent's blocks, planned as we plan ours, one level deep.
        let mut theirs = Plan::default();
        loop {
            if s.reached_end_of_combat(combat) {
                break;
            }
            let step = match self.work_limit {
                Some(limit) => next_within(
                    &mut s,
                    self.t,
                    self.x,
                    &mut inline,
                    AdvanceUntil::EndOfCombat(combat),
                    limit,
                ),
                None => Some(next(&mut s, self.t, self.x, &mut inline)),
            };
            let d = match step {
                None if s.reached_end_of_combat(combat) => {
                    break;
                }
                None => return None,
                Some(Step::Over(_)) => break,
                Some(Step::Decide(d)) => d,
            };
            let c = match (d.kind, d.player == self.me) {
                (DecisionKind::Priority, _) => Choice(0),
                (DecisionKind::Attacker | DecisionKind::Blocker, true) => {
                    let mut c = None;
                    while c.is_none()
                        && let Some(&p) = plan.peek()
                    {
                        c = declare(&s, &d, p);
                        pending = Some(follow_up(p));
                        // Every attacker is declared one decision at a time, until none is
                        // left.
                        if c.is_none() || !matches!(p, Declare::Every(_)) {
                            plan.next();
                        }
                    }
                    c.unwrap_or_else(|| option(&d, Opt::Done).unwrap_or(Choice(0)))
                }
                (DecisionKind::AttackTarget | DecisionKind::BlockTarget, true) => pending
                    .take()
                    .and_then(|want| option(&d, want))
                    .unwrap_or(Choice(0)),
                // An opponent declaring attackers here would be past this combat.
                (DecisionKind::Attacker, false) => option(&d, Opt::Done).unwrap_or(Choice(0)),
                (DecisionKind::Blocker, false) if !blocks => {
                    option(&d, Opt::Done).unwrap_or(Choice(0))
                }
                (DecisionKind::Blocker | DecisionKind::BlockTarget, false) if !self.nested => {
                    let mut sim = Sim {
                        t: self.t,
                        policy: self.policy,
                        x: &mut *self.x,
                        me: d.player,
                        foe: self.me,
                        plan: &mut theirs,
                        nested: true,
                        work_limit: self.work_limit,
                        judgments: PhantomData::<J>,
                    };
                    sim.plan_choice(&s, &d)?
                }
                _ => self
                    .policy
                    .choose(self.t, Observation::new(&s, d.decider), &d),
            };
            if !self.room(2) {
                return None;
            }
            apply(&mut s, self.t, self.x, &mut inline, c);
        }
        // The loop can stop right after `apply`, before the engine's `next` recomputes the
        // permanents' characteristics, so a change in combat (a creature that died to combat
        // damage, say) would leave them stale for the score to read.
        rederive(&mut s, self.t).ok()?;
        Some(self.score(&s, s.turn().active() == self.me))
    }

    /// A position's score for us: the permanents' values on each side, other than lands,
    /// and life, which counts for more as it runs low; and the
    /// damage the opponent's creatures could swing back with next turn past our blockers.
    fn score(&self, s: &State<L>, ours: bool) -> i32 {
        match s.outcome() {
            Some(Outcome::Win(p)) if p == self.me => return DECIDED,
            Some(Outcome::Win(_)) => return -DECIDED,
            Some(_) => return 0,
            None => {}
        }
        let me = self.me;
        let p = self.policy.view(self.t, Observation::new(s, me), me, true);
        let mut e: i64 = 0;
        for &slot in s.battlefield() {
            if s.derived(slot).types.intersects(Types::LAND) {
                continue;
            }
            let v = i64::from(
                p.value(slot)
                    + if self.policy.appraises_walkers()
                        && s.derived(slot).types.intersects(Types::PLANESWALKER)
                    {
                        walker::value(self.t, s, slot)
                    } else {
                        0
                    },
            );
            let mult = i64::try_from(s.multiplicity(slot)).unwrap_or(i64::MAX);
            let weighted = v.saturating_mul(mult);
            e = if s.controller(slot) == me {
                e.saturating_add(weighted)
            } else {
                e.saturating_sub(weighted)
            };
        }
        let mine = J::life(self.t, s, me);
        // The creatures of the opponent who threatens most are a clock on us, the more so the
        // lower our life. Only that opponent's swing back is modeled.
        let leader = p.leader();
        e = e.saturating_sub(clock_damage(s, leader).saturating_mul(if mine <= 10 {
            3
        } else {
            1
        }));
        e = e.saturating_add(life(mine).saturating_sub(life(J::life(self.t, s, self.foe))));
        // After our attack, our attackers stay tapped through their turn; after our blocks,
        // all of ours untap before they attack again.
        let back = swing_back(s, me, leader, !ours, mine <= 5);
        let to_us = if back >= mine {
            i64::from(DEAD_ON_BOARD)
        } else {
            life(mine).saturating_sub(life(mine.saturating_sub(back)))
        };
        // Or they swing at a planeswalker of ours instead.
        let to_walker = s
            .battlefield()
            .iter()
            .filter(|&&w| {
                s.controller(w) == me && s.derived(w).types.intersects(Types::PLANESWALKER)
            })
            .map(|&w| {
                if back >= vellum_engine::Number::to_i64(s.object(w).counters().loyalty) {
                    i64::from(p.value(w))
                } else {
                    6i64.saturating_mul(back)
                }
            })
            .max()
            .unwrap_or(0);
        let risk = if ours {
            J::tapped_risk(self.t, s, me, &p)
        } else {
            0
        };
        e.saturating_sub(to_us.max(to_walker))
            .saturating_sub(i64::from(risk))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}
