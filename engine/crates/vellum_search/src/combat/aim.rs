//! What the combat planner's attackers attack (`combat.rs`): a defending player or a
//! planeswalker, which players are weighed when there are several, and whose life a plan's
//! score weighs against ours.

use vellum_engine::card::Types;
use vellum_engine::{Large, LargeSlot, Layout, Observation, Opt, Seat, Slot, Small, State};

use super::{Declare, Judgments, Sim};

/// What a planned attacker attacks: a defending player or a planeswalker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Aim<L: Layout = Small> {
    Player(Seat),
    Walker(L::Slot),
}

impl<L: Layout> Aim<L> {
    /// The same aim in [`Large`], by the same slot.
    pub(super) fn widen(self) -> Aim<Large>
    where
        L: Layout<Slot = Slot>,
    {
        match self {
            Aim::Player(p) => Aim::Player(p),
            Aim::Walker(w) => Aim::Walker(LargeSlot::from(w)),
        }
    }
}

impl<L: Layout, J: Judgments<L>> Sim<'_, L, J> {
    /// What an attacker could attack: the players weighed, then each planeswalker a defending
    /// player controls. With one defending player, that player. With several, the first in
    /// turn order whose life `attackers` deal all together, if any, then the one who threatens
    /// most ([`crate::threat::leader`]), if that is another.
    pub(super) fn defenders(&self, s: &State<L>, attackers: &[L::Slot]) -> Vec<Aim<L>> {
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
    pub(super) fn leader(&self, s: &State<L>, who: Seat) -> Seat {
        self.policy
            .view(self.t, Observation::new(s, who), who, true)
            .leader()
    }

    /// The opponent whose life the score of `plan` weighs ([`Sim::foe`]): the player its
    /// attackers attack most, or what `pending` attacks, or else the one who threatens most.
    pub(super) fn foe_of(
        &self,
        s: &State<L>,
        plan: &[Declare<L>],
        pending: Option<Opt<L>>,
    ) -> Seat {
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
}
