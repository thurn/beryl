//! Search on a [`Small`] game going on in [`Large`] where the game outgrows `Small`, as a
//! session's game does (`vellum_session`'s `Boards`).
//!
//! The engine stalls a game, `Outcome::Stalled(StallReason::Capacity)`, when one of its
//! layout's capacities runs out, and some things only `Large` holds at all: a subgame, and the
//! mana spent on an activated ability's X ([`vellum_engine::Layout::Spent`]). A search that
//! scored such a stall as a draw would misjudge every action whose result `Small` cannot hold,
//! as activating Illusionary Mask for one mana or more. So an iteration or a rollout that
//! stalls this way is played again with the same random streams. A rollout, which makes its
//! own choices, is played again in `Large` from its start. A tree's walk, whose choices were
//! made for `Small`'s decisions, is played again in `Small` up to the engine call that ran out
//! and goes on in `Large` from the state before that call ([`Rerun`]), and so is a turn
//! search's scoring line (`TurnSearch::score_rerun` in `long::turn::wide`). Widening is lossless
//! ([`State::widen`]), so the game goes on past where `Small` ran out.
//!
//! Nothing here runs unless a game stalls, and a rollout in the decks it was written for (the removed WU Control mirror) never did,
//! so the search's ordinary path pays only for a check of the outcome after each iteration.

use vellum_engine::layout::PerLayout;
use vellum_engine::{
    Choice, Decision, GameTable, Large, Layout, Outcome, Replay, Scratch, Small, StallReason,
    State, Step, apply, next,
};

/// The function that widens a state of a layout into [`Large`]: none for `Large` itself.
struct Widener;

impl PerLayout for Widener {
    type Of<L: Layout> = Option<fn(&State<L>) -> State<Large>>;
}

/// Whether a layout can widen into [`Large`]: `true` for [`Small`], `false` for [`Large`].
struct CanWiden;

impl PerLayout for CanWiden {
    type Of<L: Layout> = bool;
}

/// Whether a state in layout `L` can widen into [`Large`] (`true` for [`Small`], `false` for
/// [`Large`]).
#[inline]
pub(crate) fn can_widen<L: Layout>() -> bool {
    L::of::<CanWiden>(true, false)
}

/// Whether the engine stalled `s` because a capacity of its layout ran out.
#[inline]
pub(crate) fn ran_out<L: Layout>(s: &State<L>) -> bool {
    s.outcome() == Some(Outcome::Stalled(StallReason::Capacity))
}

/// `s` in [`Large`], if it is a [`Small`] state. A `Large` state has nowhere wider to go, so a
/// capacity that runs out there leaves its game stalled.
pub(crate) fn widened<L: Layout>(s: &State<L>) -> Option<State<Large>> {
    let widen = L::of::<Widener>(Some(State::<Small>::widen), None)?;
    Some(widen(s))
}

/// Charges the engine work done in `replay`, a replay's scratch, to `x`, the scratch whose
/// counts a search's budget reads.
pub(crate) fn charge<L: Layout, M: Layout>(x: &mut Scratch<L>, replay: &Scratch<M>) {
    x.counts.decisions += replay.counts.decisions;
    x.counts.silent += replay.counts.silent;
    x.counts.state_copies += replay.counts.state_copies;
}

/// A [`Small`] game played again from a start with the choices it made the first time, which
/// goes on in [`Large`] from the first engine call that runs out of `Small`'s room: the state
/// before that call is widened and the call made again there, as a session's game widens
/// (`vellum_session`'s `Boards`).
///
/// Playing the same choices in `Large` from the start would not reach the same point, because
/// the two layouts do not ask the same questions. `Large` keeps identical waiting triggers as
/// one batch (`State::queue_trigger_coalescing`) and puts an untargeted batch on the stack as
/// one entry, where `Small` puts each trigger on the stack in turn, with priority between
/// their resolutions. A choice made for one of `Small`'s questions then answers a different
/// question in `Large`, or names a candidate the `Large` question does not have.
pub(crate) struct Rerun<L: Layout> {
    small: Played<L>,
    /// The game in `Large`, once a call ran out of `Small`'s room.
    large: Option<Played<Large>>,
}

/// The game a search's tree plays again ([`Rerun`]) from `s` at decision `root` with
/// `choices`, one at each decision it reaches, in `Large` from here on. For tests, which check
/// that it goes on in `Large` from the state before the call that ran out of `Small`'s room.
#[doc(hidden)]
pub fn replayed(t: &GameTable, s: State, root: &Decision, choices: &[Choice]) -> State<Large> {
    let mut game = Rerun::new(s, Some(root)).expect("a Small game widens");
    for (i, &c) in choices.iter().enumerate() {
        if i > 0 && game.next(t).is_some() {
            break;
        }
        game.apply(t, c);
    }
    game.into_large(&mut Scratch::unchecked()).0
}

/// A game played again in one layout: its state, its scratch and the question it is waiting
/// on, the root's at the start and then the last [`next`]'s.
struct Played<M: Layout> {
    s: State<M>,
    x: Scratch<M>,
    asked: Option<Decision<M>>,
}

/// An engine call of a game played again.
#[derive(Clone, Copy)]
enum Call {
    Next,
    Apply(Choice),
}

impl<L: Layout> Rerun<L> {
    /// The game from `s`, waiting on `root` if it is known, or none if `L` is `Large`, which
    /// has nowhere wider to go.
    pub(crate) fn new(s: State<L>, root: Option<&Decision<L>>) -> Option<Self> {
        can_widen::<L>().then(|| Self {
            small: Played::new(s, root.cloned()),
            large: None,
        })
    }

    /// Advances to the next decision, and returns the game's outcome if it ended instead.
    pub(crate) fn next(&mut self, t: &GameTable) -> Option<Outcome> {
        self.call(t, Call::Next)
    }

    /// Applies `c`, the choice the game made the first time at the decision it is waiting on.
    pub(crate) fn apply(&mut self, t: &GameTable, c: Choice) {
        self.call(t, Call::Apply(c));
    }

    /// Turns on the stops below a tree's root ([`crate::mcts::smart`]).
    pub(crate) fn smart(&mut self) {
        match &mut self.large {
            Some(large) => crate::mcts::smart(&mut large.s),
            None => crate::mcts::smart(&mut self.small.s),
        }
    }

    /// The turns the game has taken.
    pub(crate) fn elapsed_turns(&self) -> u16 {
        match &self.large {
            Some(large) => large.s.elapsed_turns(),
            None => self.small.s.elapsed_turns(),
        }
    }

    /// The game in `Large` from here on, widened now if no call has run out yet, with the
    /// scratch to go on with. The work done in `Small` is charged to `x`.
    pub(crate) fn into_large(self, x: &mut Scratch<L>) -> (State<Large>, Scratch<Large>) {
        charge(x, &self.small.x);
        let large = self.large.unwrap_or_else(|| {
            Played::new(widened(&self.small.s).expect("a Small state widens"), None)
        });
        (large.s, large.x)
    }

    fn call(&mut self, t: &GameTable, call: Call) -> Option<Outcome> {
        if let Some(large) = &mut self.large {
            return large.make(t, call);
        }
        let before = self.small.s.clone();
        let over = self.small.make(t, call);
        if !ran_out(&self.small.s) {
            return over;
        }
        let mut large = Played::new(widened(&before).expect("a Small state widens"), None);
        let over = large.make(t, call);
        self.large = Some(large);
        over
    }
}

impl<M: Layout> Played<M> {
    fn new(s: State<M>, asked: Option<Decision<M>>) -> Self {
        let mut x = Scratch::<M>::unchecked();
        x.counts.copied();
        Self { s, x, asked }
    }

    /// Makes `call`; returns the outcome if the game ended. Debug builds check that each
    /// choice is one of its question's candidates, which a game played again with the choices
    /// of a different game would break.
    fn make(&mut self, t: &GameTable, call: Call) -> Option<Outcome> {
        match call {
            Call::Next => match next(&mut self.s, t, &mut self.x, &mut Replay) {
                Step::Over(outcome) => {
                    self.asked = None;
                    Some(outcome)
                }
                Step::Decide(d) => {
                    self.asked = Some(d);
                    None
                }
            },
            Call::Apply(c) => {
                let d = self.asked.take();
                debug_assert!(
                    d.as_ref().is_none_or(|d| d.accepts(c)),
                    "a replayed choice {c:?} that its decision does not accept: {d:?}"
                );
                apply(&mut self.s, t, &mut self.x, &mut Replay, c);
                None
            }
        }
    }
}
