//! The rollout loop and the answer sources it plays with.

use vellum_engine::card::Ability;
use vellum_engine::{
    AdvanceUntil, Answers, Choice, Decision, GameTable, Layout, Observation, Outcome, Replay,
    Scratch, State, Step, apply, apply_decided, next, next_within,
};

use crate::mcts::smart;

use super::{RolloutPolicy, Softmax};

/// The rollout policy as an inline answer source (§7.3): a resolving body asks it and runs on,
/// so a rollout never pauses.
pub struct Inline<'a> {
    pub policy: &'a RolloutPolicy,
    pub t: &'a GameTable,
}

impl<L: Layout> Answers<L> for Inline<'_> {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, obs: Observation<'_, L>, d: &Decision<L>) -> Option<Choice> {
        Some(self.policy.choose(self.t, obs, d))
    }

    fn answer_for_ability(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        ability: &'static Ability,
    ) -> Option<Choice> {
        Some(self.policy.inline_counter_payment(self.t, obs, d, ability))
    }
}

/// Plays a game to its end under the rollout policy in both seats, every question answered
/// inline: the rollout loop search runs (§19.1). It copies nothing and allocates nothing.
///
/// Never inlined, so a caller's frame stays apart from the loop's: inlined into
/// `vellum_bench::rollout::counted_rollout`, it left Callgrind unable to follow that frame,
/// and the rollout benchmark counted half the work.
#[inline(never)]
pub fn rollout<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
) -> Outcome {
    rollout_to(s, t, x, policy, u16::MAX).expect("a game ends before turn 65535")
}

/// [`rollout`], cut off at the first decision once `turn` turns have started across the
/// playthrough ([`vellum_engine::State::elapsed_turns`]): the game's outcome if it ends before then, else
/// none, the state left at that decision. A rollout is never cut off in a subgame, whose
/// position is of another game than the one being searched: it plays the subgame out and
/// stops at the first decision back in the main game.
pub fn rollout_to<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    turn: u16,
) -> Option<Outcome> {
    let mut inline = Inline { policy, t };
    play_out(s, t, x, &mut inline, turn, u64::MAX, policy.combos(), |_, obs, d| {
        policy.choose(t, obs, d)
    })
}

/// [`rollout_to`] with every decision, inline ones too, drawn by `soft`
/// ([`RolloutPolicy::choose_soft`]).
pub fn soft_rollout_to<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
    turn: u16,
) -> Option<Outcome> {
    soft_rollout_capped(s, t, x, policy, soft, turn, u64::MAX)
}

/// [`soft_rollout_to`], also cut off at the first decision once the rollout has spent `steps`
/// of `x`'s `decision_work`, so that a search's leaf
/// costs at most about its share of the decision's work however long the game it plays out
/// is. As a turn cutoff, a step cutoff never stops a subgame.
pub(crate) fn soft_rollout_capped<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
    turn: u16,
    steps: u64,
) -> Option<Outcome> {
    let mut inline = SoftInline {
        policy,
        t,
        soft,
        record: |_: Observation<'_, L>, _: &Decision<L>, _: Choice| {},
    };
    let limit = x.counts.decision_work().saturating_add(steps);
    let combos = policy.combos();
    play_out(s, t, x, &mut inline, turn, limit, combos, SoftInline::choose)
}

/// [`soft_rollout_to`] to the end of the game.
pub fn soft_rollout<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
) -> Outcome {
    soft_rollout_to(s, t, x, policy, soft, u16::MAX).expect("a game ends before turn 65535")
}

pub(crate) enum RolloutEnd {
    Outcome(Outcome),
    Cutoff,
}

/// A softmax rollout with a hard allowance for decisions and copies. Returns
/// `None` if the allowance ran out.
pub(crate) fn soft_rollout_within<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
    turn: u16,
    work_limit: u64,
) -> Option<RolloutEnd> {
    let mut inline = SoftInline {
        policy,
        t,
        soft,
        record: |_: Observation<'_, L>, _: &Decision<L>, _: Choice| {},
    };
    play_within(s, t, x, &mut inline, turn, work_limit)
}

fn play_within<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    inline: &mut SoftInline<'_, '_, impl FnMut(Observation<'_, L>, &Decision<L>, Choice)>,
    turn: u16,
    work_limit: u64,
) -> Option<RolloutEnd> {
    // A playthrough's turn count can saturate even when its current game is young.
    // An unbounded turn horizon still leaves the rollout's work limit in force.
    loop {
        match next_within(s, t, x, inline, AdvanceUntil::WorkLimit, work_limit)? {
            Step::Over(outcome) => return Some(RolloutEnd::Outcome(outcome)),
            Step::Decide(_) if turn != u16::MAX && s.elapsed_turns() >= turn && !s.in_subgame() => {
                return Some(RolloutEnd::Cutoff);
            }
            Step::Decide(d)
                if !inline.policy.combos().is_empty() && std::env::var_os("COMBO_TERMINAL_OFF").is_none()
                    && crate::combo::wins(t, s, &d, inline.policy.combos()) =>
            {
                return Some(RolloutEnd::Outcome(Outcome::Win(d.decider)));
            }
            Step::Decide(d) => {
                let c = inline.choose(Observation::new(s, d.decider), &d);
                // An inline answer does not need a transactional copy.
                apply_decided(s, t, x, inline, &d, c);
            }
        }
    }
}

/// Plays the forced root choice of a search, then rolls out the game. Calls `record` for
/// every policy answer, including those asked inline during resolution.
pub fn soft_rollout_after<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
    choice: Choice,
    record: impl FnMut(Observation<'_, L>, &Decision<L>, Choice),
) -> Outcome {
    soft_rollout_after_within(s, t, x, policy, soft, choice, record, u64::MAX)
        .expect("a game ends before turn 65535")
}

/// The forced move and rollout, with the same engine work limit for recorded and unrecorded play.
#[allow(clippy::too_many_arguments)]
pub(crate) fn soft_rollout_after_within<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    policy: &RolloutPolicy,
    soft: &mut Softmax<'_>,
    choice: Choice,
    record: impl FnMut(Observation<'_, L>, &Decision<L>, Choice),
    work_limit: u64,
) -> Option<Outcome> {
    // Applying the root through Replay can take two state copies.
    if work_limit.saturating_sub(x.counts.decision_work()) < 2 {
        return None;
    }
    apply(s, t, x, &mut Replay, choice);
    smart(s);
    s.reseed(soft.rng.next_u64());
    let mut inline = SoftInline {
        policy,
        t,
        soft,
        record,
    };
    match play_within(s, t, x, &mut inline, u16::MAX, work_limit)? {
        RolloutEnd::Outcome(outcome) => Some(outcome),
        RolloutEnd::Cutoff => None,
    }
}

/// The rollout loop: `answers` answers inline, `choose` every decision `next` returns. It stops
/// at the first decision outside a subgame once `turn` turns have started or `x`'s
/// `decision_work` has reached `limit`.
fn play_out<A: Answers<L>, L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    answers: &mut A,
    turn: u16,
    limit: u64,
    combos: &[&'static vellum_engine::card::ComboDef],
    mut choose: impl FnMut(&mut A, Observation<'_, L>, &Decision<L>) -> Choice,
) -> Option<Outcome> {
    loop {
        match next(s, t, x, answers) {
            Step::Over(outcome) => return Some(outcome),
            Step::Decide(_)
                if (turn != u16::MAX && s.elapsed_turns() >= turn
                    || x.counts.decision_work() >= limit)
                    && !s.in_subgame() =>
            {
                return None;
            }
            Step::Decide(d) if !combos.is_empty() && std::env::var_os("COMBO_TERMINAL_OFF").is_none() && crate::combo::wins(t, s, &d, combos) => {
                return Some(Outcome::Win(d.decider));
            }
            Step::Decide(d) => {
                let c = choose(answers, Observation::new(s, d.decider), &d);
                apply_decided(s, t, x, answers, &d, c);
            }
        }
    }
}

/// [`Inline`] for a softmax rollout.
struct SoftInline<'a, 'r, R> {
    policy: &'a RolloutPolicy,
    t: &'a GameTable,
    soft: &'a mut Softmax<'r>,
    record: R,
}

impl<R> SoftInline<'_, '_, R> {
    fn choose<L: Layout>(&mut self, obs: Observation<'_, L>, d: &Decision<L>) -> Choice
    where
        R: FnMut(Observation<'_, L>, &Decision<L>, Choice),
    {
        let choice = self.policy.choose_soft(self.t, obs, d, self.soft);
        (self.record)(obs, d, choice);
        choice
    }
}

impl<L: Layout, R: FnMut(Observation<'_, L>, &Decision<L>, Choice)> Answers<L>
    for SoftInline<'_, '_, R>
{
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, obs: Observation<'_, L>, d: &Decision<L>) -> Option<Choice> {
        Some(self.choose(obs, d))
    }

    fn answer_for_ability(
        &mut self,
        obs: Observation<'_, L>,
        d: &Decision<L>,
        ability: &'static Ability,
    ) -> Option<Choice> {
        let choice = self.policy.inline_counter_payment(self.t, obs, d, ability);
        (self.record)(obs, d, choice);
        Some(choice)
    }
}
