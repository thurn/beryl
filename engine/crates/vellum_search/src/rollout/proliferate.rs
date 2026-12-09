//! The rollout policy's answer to a proliferate ([`Purpose::Proliferate`]): which permanent or
//! player to give one more counter of each kind it has, or the end of the choice.
//!
//! The default answer, the first option, is the end, so a rollout would never proliferate.
//! The policy scores each candidate from the counters it holds: each kind good for its holder
//! counts one, each kind bad for its holder counts minus one, and the sum is negated for an
//! opponent or a permanent an opponent controls. It picks the first candidate whose score is
//! positive, and the end once none is left. Counters are public, so it reads only what the
//! deciding seat sees.
//!
//! [`Purpose::Proliferate`]: vellum_engine::card::Purpose::Proliferate

use vellum_engine::state::CounterKind;
use vellum_engine::{Choice, Decision, Layout, Opt, Seat};

use super::Pick;
use super::policy::Policy;

impl<L: Layout> Policy<'_, L> {
    /// The answer to a [`Purpose::Proliferate`] pick: the first candidate with a positive
    /// score, or the end.
    ///
    /// [`Purpose::Proliferate`]: vellum_engine::card::Purpose::Proliferate
    pub(super) fn proliferate(&self, d: &Decision<L>, pick: &mut Pick<'_, '_>) -> Choice {
        let s = self.obs.shown();
        pick.choose_fixed(d, |c| match c.option() {
            Some(Opt::Done) => Some(0),
            Some(Opt::Player(player)) => {
                let score = s.player_counters(player).map(|(kind, _)| worth(kind)).sum();
                positive(self.signed(player, score))
            }
            Some(Opt::Object(slot)) => {
                let score = s.counters(slot).iter().map(|(kind, _)| worth(kind)).sum();
                positive(self.signed(self.obs.controller(slot), score))
            }
            _ => None,
        })
    }

    /// `score`, a candidate's worth to `holder`, as the deciding seat sees it.
    fn signed(&self, holder: Seat, score: i32) -> i32 {
        if holder == self.me { score } else { -score }
    }
}

/// One for a candidate worth proliferating onto, which ties every other such candidate so
/// that the first offered is taken; none for any other, so that the end wins over it.
fn positive(score: i32) -> Option<i32> {
    (score > 0).then_some(1)
}

/// What one more counter of `kind` is worth to whoever holds it: minus one for the kinds that
/// harm their holder, one for every other.
fn worth(kind: CounterKind) -> i32 {
    match kind {
        CounterKind::MinusOne
        | CounterKind::Stun
        | CounterKind::Poison
        | CounterKind::Age
        | CounterKind::Doom
        | CounterKind::Bounty => -1,
        _ => 1,
    }
}
