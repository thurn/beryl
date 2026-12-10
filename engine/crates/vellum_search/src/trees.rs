//! Shared scaffolding for the crate's Monte Carlo tree searchers ([`crate::Mcts`] and
//! [`crate::LongSearch`]): deterministic per-decision seeding, sight-based determinization,
//! own-stack priority skipping, and tree reuse across consecutive decisions.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use vellum_engine::rng::SplitMix64;
use vellum_engine::state::{Affects, Duration, Payload};
use vellum_engine::{
    Candidates, Choice, Decision, DecisionKind, GameTable, Layout, Observation, Opt, Replay,
    Scratch, SlotId, State, Step, TurnStep, apply, next, observe,
};

use crate::mcts::smart;
use crate::{AgentDecision, Sight};

/// The trees of a decision just answered, and what reusing them for the next one requires.
#[derive(Debug)]
pub(crate) struct Kept<L: Layout, T> {
    trees: Vec<T>,
    chain: AgentDecision,
    choice: Choice,
    /// Each slot's incarnation, and whether the deciding player knew its card, then.
    seen: Vec<(u16, bool)>,
    /// The card the choice names, which it may move: the spell cast, the land played.
    moves: Option<L::Slot>,
}

impl<L: Layout, T> Kept<L, T> {
    /// Records `trees` after answering `d` (seen in `obs`) with `choice`, as part of the reuse
    /// chain that began at `chain`.
    pub(crate) fn new(
        trees: Vec<T>,
        chain: AgentDecision,
        choice: Choice,
        obs: Observation<'_, L>,
        d: &Decision<L>,
    ) -> Self {
        Self {
            trees,
            chain,
            choice,
            seen: L::Slot::all()
                .map(|slot| (obs.object(slot).incarnation(), obs.knows(slot)))
                .collect(),
            moves: names(d, choice),
        }
    }

    /// The decision whose fresh search planted these trees.
    pub(crate) fn chain(&self) -> AgentDecision {
        self.chain
    }

    /// Moves the kept trees down to the chosen child via `step`, if `obs` shows no unexpected
    /// zone changes or newly learned cards since the last decision and every tree accepts the
    /// descent. Returns the trees and the chain start decision on success.
    pub(crate) fn descend(
        self,
        obs: Observation<'_, L>,
        mut step: impl FnMut(&mut T, Choice) -> bool,
    ) -> Option<(Vec<T>, AgentDecision)> {
        // CR 400.7: "An object that moves from one zone to another becomes a new object
        // with no memory of, or relation to, its previous existence", so a new incarnation is
        // a zone change.
        for (slot, &(incarnation, knew)) in L::Slot::all().zip(&self.seen) {
            let now = obs.object(slot).incarnation();
            if obs.knows(slot) != knew || (now != incarnation && self.moves != Some(slot)) {
                return None;
            }
        }
        let mut trees = self.trees;
        for tree in &mut trees {
            if !step(tree, self.choice) {
                return None;
            }
        }
        Some((trees, self.chain))
    }
}

/// The deterministic seed stream for decision `decision` of an agent seeded with `seed`.
pub(crate) fn decision_seeds(seed: u64, decision: AgentDecision) -> SplitMix64 {
    // The `decision`th output of the agent's stream, computed directly.
    SplitMix64::new(
        SplitMix64::new(
            seed.wrapping_add(u64::from(decision.0).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        )
        .next_u64(),
    )
}

/// A full game state sampled from `obs` according to `sight`, using `rng`.
pub(crate) fn deal<L: Layout>(
    t: &GameTable,
    sight: Sight,
    obs: Observation<'_, L>,
    rng: &mut SplitMix64,
) -> State<L> {
    match sight {
        Sight::Hidden => obs.determinize(t, rng),
        Sight::Hands => obs.determinize_libraries(t, rng),
        Sight::Omniscient => {
            let mut s = obs.unmasked_root().clone();
            s.reseed(rng.next_u64());
            s
        }
    }
}

/// Whether `d` is priority with the player's own spell or ability on top of the stack,
/// which searchers pass unsearched: over 400 expert mirror games that was 27 of 159
/// decisions per seat a game, and the expert never acted there.
pub(crate) fn passes_own_stack<L: Layout>(obs: Observation<'_, L>, d: &Decision<L>) -> bool {
    d.kind == DecisionKind::Priority
        && obs
            .stack()
            .last()
            .is_some_and(|e| e.controller() == d.player)
}

/// The active player's pass in their precombat main phase, remembered so that the same
/// position in their postcombat main phase passes without a second search.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PassedMain(Option<(u16, u64)>);

/// Which main phase `d` is, if it is priority for the active player with an empty stack.
fn own_main<L: Layout>(obs: Observation<'_, L>, d: &Decision<L>) -> Option<TurnStep> {
    let turn = obs.turn();
    (d.kind == DecisionKind::Priority
        && d.player == turn.active()
        && obs.stack().is_empty()
        && matches!(
            turn.step(),
            TurnStep::PrecombatMain | TurnStep::PostcombatMain
        ))
    .then(|| turn.step())
}

/// A hash of what `obs` shows, except the turn step: the turn, both players, and every
/// slot's object as far as the viewer knows it. `None` while a trigger waits, which the
/// hash does not cover.
fn fingerprint<L: Layout>(obs: Observation<'_, L>) -> Option<u64> {
    if !obs.triggers().is_empty() {
        return None;
    }
    let mut h = DefaultHasher::new();
    obs.turn().number().hash(&mut h);
    obs.turn().active().hash(&mut h);
    for p in obs.players().in_seat_order() {
        obs.player(p).hash(&mut h);
    }
    obs.effects().len().hash(&mut h);
    for slot in L::Slot::all() {
        obs.knows(slot).hash(&mut h);
        obs.object(slot).hash(&mut h);
    }
    Some(h.finish())
}

impl PassedMain {
    /// Forgets what was remembered, as when a game is resumed or taken back.
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    /// Notes that the agent answered `d` (seen in `obs`) with `choice`: a pass in the
    /// precombat main phase is remembered, any other answer there is not, and nothing
    /// survives into another turn.
    pub(crate) fn answered<L: Layout>(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        choice: Choice,
    ) {
        let turn = obs.turn().number();
        if self.0.is_some_and(|(t, _)| t != turn) {
            self.0 = None;
        }
        if own_main(obs, d) == Some(TurnStep::PrecombatMain) {
            self.0 = (d.candidates.option(choice) == Some(Opt::Pass))
                .then(|| fingerprint(obs).map(|print| (turn, print)))
                .flatten();
        }
    }

    /// Whether `d` is the active player's postcombat main phase priority, in the turn of a
    /// remembered precombat pass, with nothing shown that differs from then. The caller
    /// also checks that its default answer is a pass before skipping the search.
    pub(crate) fn unchanged<L: Layout>(&self, obs: Observation<'_, L>, d: &Decision<L>) -> bool {
        own_main(obs, d) == Some(TurnStep::PostcombatMain)
            && self.0.is_some_and(|(turn, print)| {
                turn == obs.turn().number() && fingerprint(obs) == Some(print)
            })
    }
}

/// Advances a fixed-world root `state` by applying `c` under the smart stops, returning the
/// next state only if it reaches `d` with no other decision between and shows everything `obs`
/// shows: had another player acted in the game, a tapped permanent, a counter or an entry on
/// the stack would differ.
pub(crate) fn advance_fixed_world<L: Layout>(
    state: &State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    c: Choice,
    obs: Observation<'_, L>,
    d: &Decision<L>,
) -> Option<State<L>> {
    let mut s = state.clone();
    x.counts.copied();
    apply(&mut s, t, x, &mut Replay, c);
    smart(&mut s);
    if next(&mut s, t, x, &mut Replay) != Step::Decide(d.clone()) {
        return None;
    }
    if !shows_the_same(observe(&s, t, x, d.decider), obs) {
        return None;
    }
    Some(s)
}

/// The card a choice names, which answering it may move: the card cast, the land played,
/// the source activated (a cost may sacrifice it), the object picked.
fn names<L: Layout>(d: &Decision<L>, c: Choice) -> Option<L::Slot> {
    match d.candidates {
        Candidates::Objects(_) => d.candidates.object(c),
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
            match d.candidates.option(c)? {
                Opt::Cast { slot, .. }
                | Opt::PlayLand(slot)
                | Opt::Activate { slot, .. }
                | Opt::Object(slot) => Some(slot),
                _ => None,
            }
        }
    }
}

/// Whether two views of a game show the same: the turn, the players, the stack, the
/// waiting triggers, the effects no object shows and every slot's object as far as the
/// viewer knows it.
fn shows_the_same<L: Layout>(a: Observation<'_, L>, b: Observation<'_, L>) -> bool {
    a.turn() == b.turn()
        && a.players() == b.players()
        && a.players()
            .in_seat_order()
            .all(|p| a.player(p) == b.player(p))
        && a.stack() == b.stack()
        && a.triggers() == b.triggers()
        && unshown_effects(a).eq(unshown_effects(b))
        && L::Slot::all()
            .all(|slot| a.knows(slot) == b.knows(slot) && a.object(slot) == b.object(slot))
}

/// The continuous effects that show on no object: a permission to cast a card, the terms
/// a spell was cast on, a rule changed for a player. Each as what it does to what for how
/// long, and not when it began or what began it, which two games that show the same may
/// differ in.
fn unshown_effects<L: Layout>(
    o: Observation<'_, L>,
) -> impl Iterator<Item = (Affects<L>, Payload<L>, Duration)> {
    o.effects()
        .iter()
        .filter(|e| !matches!(e.payload, Payload::Layer(_)))
        .map(|e| (e.affected, e.payload, e.duration))
}
