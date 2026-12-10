//! Replaying a turn-search proposal or scoring line in [`Large`] when a step or rollout runs
//! out of [`Small`]'s room ([`crate::wide`]). A proposal, which makes its own choices, is
//! made again in `Large` from its start. A scoring line is played again in `Small` with the
//! choices it made, up to the engine call that ran out, and goes on in `Large` from the state
//! before that call.

use vellum_engine::{Large, Layout, SlotId, Small, apply};

use crate::wide::{can_widen, charge, ran_out, widened};

use super::{
    Charges, Choice, Continuation, Decision, GameTable, Leaf, Line, Replay, RolloutPolicy, Scratch,
    State, Step, TurnReport, TurnSearch,
};

/// Outcome of proposing continuations for one root choice in one world.
pub(super) enum Propose<L: Layout> {
    Leaves(Vec<Line<L>>),
    /// A line ran out of `Small`'s room; replay the proposal for this root choice in `Large`.
    RanOut,
}

/// The chosen continuation path and response-reservation flag from a `Large` proposal replay.
pub(super) struct WideProposal {
    pub(super) path: Option<Vec<(u64, u64)>>,
    pub(super) reserved: bool,
}

/// The choices taken by a scoring line during [`TurnSearch::finish`], stored on the stack so
/// the common `Small` path allocates nothing. If a step or the scoring rollout runs out of
/// `Small`'s room, replaying these choices in `Large` reaches the exact point where `Small`
/// stopped and goes on past it.
pub(super) struct Choices {
    buf: [Choice; 256],
    len: usize,
    overflow: Vec<Choice>,
}

impl Choices {
    pub(super) fn new() -> Self {
        Self {
            buf: [Choice(0); 256],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline]
    pub(super) fn push(&mut self, c: Choice) {
        if self.len < self.buf.len() {
            self.buf[self.len] = c;
            self.len += 1;
        } else {
            self.overflow.push(c);
        }
    }

    fn iter(&self) -> impl Iterator<Item = Choice> + '_ {
        self.buf[..self.len]
            .iter()
            .copied()
            .chain(self.overflow.iter().copied())
    }
}

impl<'a, L: Layout> TurnSearch<'a, L> {
    /// Builds a fresh `TurnSearch<Large>` with the same root viewer, scoring, turn and
    /// known slots.
    fn wide_search(&self) -> TurnSearch<'a, Large> {
        let known = L::Slot::all()
            .filter(|&slot| self.known.contains(slot))
            .map(|slot| <Large as Layout>::Slot::from_index(slot.index()))
            .collect();
        TurnSearch {
            table: self.table,
            policy: self.policy,
            viewer: self.viewer,
            bonus: self.bonus,
            turn: self.turn,
            known,
            scratch: Scratch::unchecked(),
            extra: Charges::default(),
            report: TurnReport::default(),
        }
    }

    /// Charges work and counts from a `Large` replay back to this search.
    fn charge_wide(&mut self, wide: &TurnSearch<'_, Large>) {
        charge(&mut self.scratch, &wide.scratch);
        self.extra.add(&wide.extra);
        self.report.completed += wide.report.completed;
        self.report.merged += wide.report.merged;
        self.report.reserved += wide.report.reserved;
        self.report.fallbacks += wide.report.fallbacks;
    }

    /// Replays [`TurnSearch::propose`] for `first` in `Large` from `world` widened, returning
    /// the chosen continuation path (if any leaf completed) and whether a response was reserved.
    #[cold]
    #[inline(never)]
    pub(super) fn propose_wide(
        &mut self,
        world: &State<L>,
        first: Choice,
        prefer_reserve: bool,
        limit: u64,
    ) -> Option<WideProposal> {
        let world = widened(world)?;
        let mut wide = self.wide_search();
        let remaining = limit.saturating_sub(self.spent());
        let leaves = match wide.propose(&world, None, first, remaining) {
            Propose::Leaves(leaves) => leaves,
            Propose::RanOut => unreachable!("Large never widens"),
        };
        self.charge_wide(&wide);
        let reserve = leaves.iter().find(|line| line.reserves_response());
        let reserved = reserve.is_some();
        let best = if prefer_reserve {
            reserve.or_else(|| leaves.first())
        } else {
            leaves.first()
        };
        Some(WideProposal {
            path: best.map(|line| line.path.clone()),
            reserved,
        })
    }

    /// Plays and scores one root choice in `L`, falling back to `Large` if any step of the
    /// turn or the scoring rollout runs out of `Small`'s room: [`Self::score_wide`] if the root
    /// choice itself ran out, and otherwise [`Self::score_rerun`], which plays the line again
    /// in `Small` up to the call that ran out.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn score_line(
        &mut self,
        world: &State<L>,
        d: &Decision<L>,
        first: Choice,
        policy: Option<&Continuation>,
        leaf: Leaf,
        seed: u64,
        limit: u64,
    ) -> Option<f64> {
        let mut line = self.start(world, Some(d), first, limit)?;
        if can_widen::<L>() && ran_out(&line.state) {
            return self.score_wide(world, first, None, leaf, seed, limit);
        }
        let mut choices = Choices::new();
        let finished = self.finish(&mut line, policy, false, limit, Some(&mut choices));
        if can_widen::<L>() && ran_out(&line.state) {
            return self.score_rerun(world, d, first, &choices, leaf, seed, limit);
        }
        if !finished {
            return None;
        }
        let reward = self.reward(&mut line, leaf, seed, limit);
        if can_widen::<L>() && ran_out(&line.state) {
            return self.score_rerun(world, d, first, &choices, leaf, seed, limit);
        }
        reward
    }

    /// Plays and scores one root choice in `Large` from `world` widened, following `policy`
    /// where it has a choice for an observation.
    #[cold]
    #[inline(never)]
    pub(super) fn score_wide(
        &mut self,
        world: &State<L>,
        first: Choice,
        policy: Option<&Continuation>,
        leaf: Leaf,
        seed: u64,
        limit: u64,
    ) -> Option<f64> {
        let world = widened(world)?;
        let mut wide = self.wide_search();
        let remaining = limit.saturating_sub(self.spent());
        let reward = wide
            .start(&world, None, first, remaining)
            .and_then(|mut line| {
                wide.finish(&mut line, policy, false, remaining, None)
                    .then(|| wide.reward(&mut line, leaf, seed, remaining))?
            });
        self.charge_wide(&wide);
        reward
    }

    /// Scores a `Small` line that ran out of `Small`'s room during the turn or in its scoring
    /// rollout: the line is played again in `Small` with the choices it made, `first` at the
    /// root decision `d` and then `choices`, and goes on in `Large` from the state before the
    /// engine call that ran out ([`Self::rerun`]). The rest of the turn and the scoring
    /// rollout, which make their own choices, are played in `Large`.
    ///
    /// Playing the same choices in `Large` from the start would not reach the same point,
    /// because the two layouts do not ask the same questions ([`crate::wide::Rerun`]).
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn score_rerun(
        &mut self,
        world: &State<L>,
        d: &Decision<L>,
        first: Choice,
        choices: &Choices,
        leaf: Leaf,
        seed: u64,
        limit: u64,
    ) -> Option<f64> {
        let (s, resume) = self.rerun(world, d, first, choices, limit)?;
        let mut wide = self.wide_search();
        let remaining = limit.saturating_sub(self.spent());
        let reward = wide
            .resume(s, resume, remaining)
            .and_then(|(mut line, finished)| {
                (finished || wide.finish(&mut line, None, false, remaining, None))
                    .then(|| wide.reward(&mut line, leaf, seed, remaining))?
            });
        self.charge_wide(&wide);
        reward
    }

    /// Plays `first` at the root decision `d` in `world`, then `choices` one at each decision
    /// the line reaches, until an engine call runs out of `Small`'s room. Returns the state
    /// before that call, widened into `Large`, and the call to make again there. If no call
    /// runs out, the turn ended in `Small` and the state at its end is returned, to be scored.
    /// The state is copied before each call, which costs nothing on the common path because
    /// only a line that ran out is played again.
    fn rerun(
        &mut self,
        world: &State<L>,
        d: &Decision<L>,
        first: Choice,
        choices: &Choices,
        limit: u64,
    ) -> Option<(State<Large>, Resume)> {
        let mut line = self.start(world, Some(d), first, limit)?;
        if ran_out(&line.state) {
            return Some((widened(world)?, Resume::Start(first)));
        }
        let mut choices = choices.iter();
        loop {
            if !self.room(limit, 4) {
                return None;
            }
            self.scratch.counts.copied();
            let before = (*line.state).clone();
            let step = self.advance(&mut line, limit);
            if ran_out(&line.state) {
                return Some((widened(&before)?, Resume::Advance));
            }
            let d = match step {
                Some(Step::Decide(d)) => d,
                Some(Step::Over(_)) => return Some((widened(&line.state)?, Resume::Score)),
                None if self.finished(&line) => {
                    return Some((widened(&line.state)?, Resume::Score));
                }
                None => return None,
            };
            // The first time, the line stopped here for want of work, not of room.
            let c = choices.next()?;
            if !self.room(limit, 2) {
                return None;
            }
            self.scratch.counts.copied();
            let before = (*line.state).clone();
            self.apply(&mut line, &d, c);
            if ran_out(&line.state) {
                return Some((widened(&before)?, Resume::Apply(c)));
            }
        }
    }
}

/// The engine call a line played again by [`TurnSearch::rerun`] makes again in `Large`, from
/// the state before the call that ran out of `Small`'s room.
#[derive(Clone, Copy)]
enum Resume {
    /// The root choice, and the stops below the root.
    Start(Choice),
    /// The advance to the next decision, which the rest of the turn begins with.
    Advance,
    /// The choice at the decision the line waits on.
    Apply(Choice),
    /// None: the turn ended in `Small`, and the scoring rollout ran out.
    Score,
}

impl TurnSearch<'_, Large> {
    /// The line from `s`, a state widened from `Small`, with `resume`, the engine call that
    /// ran out of `Small`'s room, made again, and whether its turn is over.
    fn resume(
        &mut self,
        s: State<Large>,
        resume: Resume,
        limit: u64,
    ) -> Option<(Line<Large>, bool)> {
        match resume {
            Resume::Start(first) => Some((self.start(&s, None, first, limit)?, false)),
            Resume::Advance => Some((Line::new(s), false)),
            Resume::Apply(c) => {
                if !self.room(limit, 2) {
                    return None;
                }
                let mut line = Line::new(s);
                apply(
                    &mut line.state,
                    self.table,
                    &mut self.scratch,
                    &mut Replay,
                    c,
                );
                Some((line, false))
            }
            Resume::Score => Some((Line::new(s), true)),
        }
    }
}

/// A turn-search line played again ([`TurnSearch::rerun`]) from `s` at the root decision
/// `root` with `choices`, the first at the root and then one at each decision it reaches, in
/// a turn search whose turn ends `turns` turns after the root's. Returns the state the line
/// goes on from in `Large`, with the call that ran out of `Small`'s room made again, and the
/// line's score by evaluation at the end of its turn. For tests, which check that it goes on
/// in `Large` from the state before the call that ran out.
#[doc(hidden)]
pub fn turn_replayed(
    t: &GameTable,
    s: &State<Small>,
    root: &Decision<Small>,
    choices: &[Choice],
    turns: u16,
) -> (State<Large>, Option<f64>) {
    let policy = RolloutPolicy::new(t);
    let mut search = TurnSearch {
        table: t,
        policy: &policy,
        viewer: root.decider,
        bonus: false,
        turn: s.elapsed_turns().saturating_add(turns),
        known: <Small as Layout>::Slot::all().collect(),
        scratch: Scratch::unchecked(),
        extra: Charges::default(),
        report: TurnReport::default(),
    };
    let (&first, rest) = choices.split_first().expect("a root choice");
    let mut recorded = Choices::new();
    for &c in rest {
        recorded.push(c);
    }
    let (wide, resume) = search
        .rerun(s, root, first, &recorded, u64::MAX)
        .expect("the line is played again");
    let mut large = search.wide_search();
    let (line, _) = large
        .resume(wide, resume, u64::MAX)
        .expect("the call is made again");
    let score = search.score_rerun(s, root, first, &recorded, Leaf::Eval, 0, u64::MAX);
    (*line.state, score)
}
