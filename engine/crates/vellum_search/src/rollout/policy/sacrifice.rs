//! The rollout policy for activated abilities whose costs spend permanents or life the policy
//! would rather keep: a cost that sacrifices a land, such as Baloth Prime's "{4}, Sacrifice a
//! land: You gain 2 life" and Zuran Orb's "Sacrifice a land: You gain 2 life", which scored as
//! any other activation would let a rollout sacrifice every land it has for a little life, and a
//! cycling cost that sacrifices a permanent or pays life.

use vellum_engine::Layout;
use vellum_engine::card::{
    Ability, Behavior, CostAction, CostPart, Effect, Found, Players, Subject, TriggerEvent,
};
use vellum_engine::card::{FaceIx, Types};
use vellum_engine::event::EventKind;
use vellum_engine::filter::Filter;

use super::Policy;

impl<L: Layout> Policy<'_, L> {
    /// The score of activating `a` when its cost sacrifices a land, or `None` where it is
    /// scored as any other activation. Such an activation scores 0, so a rollout never chooses
    /// it, unless the activating player controls a permanent with an ability that triggers when
    /// they sacrifice a land, as Baloth Prime's "Whenever you sacrifice a land, create a tapped
    /// 4/4 green Beast creature token" does. Then it is scored as any other activation, as one
    /// that creates a creature token is. It reads only the activating player's own battlefield,
    /// which every player sees. An ability that puts a land onto the battlefield in its place,
    /// as Elvish Reclaimer's "{2}, {T}, Sacrifice a land: Search your library for a land card,
    /// put it onto the battlefield tapped" does, spends no land and is scored as any other.
    #[cold]
    #[inline(never)]
    pub(super) fn land_sacrifice_worth(&self, a: &Ability) -> Option<i32> {
        let sacrifices_land = a.cost().parts().iter().any(|part| {
            matches!(
                part,
                CostPart::Chosen(CostAction::Sacrifice, chosen) if names_lands(&chosen.filter)
            )
        });
        if !sacrifices_land || replaces_land(a) {
            return None;
        }
        (!self.rewards_land_sacrifice()).then_some(0)
    }

    /// Whether the deciding player controls a permanent whose ability triggers when they
    /// sacrifice a land. Only a game with an ability that triggers on a sacrifice looks.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the abilities printed on the face up of a permanent"
    )]
    fn rewards_land_sacrifice(&self) -> bool {
        if !self.t.listens_any().hears(EventKind::Sacrificed) {
            return false;
        }
        self.obs.battlefield().iter().any(|&slot| {
            if self.obs.controller(slot) != self.me {
                return false;
            }
            let Some(card) = self.obs.card(slot) else {
                return false;
            };
            let face = self.obs.object(slot).face();
            if face == FaceIx::DOWN {
                return false;
            }
            self.t.def(card).face(face).abilities.iter().any(|ability| {
                ability.trigger().is_some_and(|trigger| {
                    trigger.event == TriggerEvent::Sacrifices
                        && matches!(trigger.whose, Players::You | Players::EachPlayer)
                        && matches!(
                            trigger.subject,
                            Subject::A(filter) | Subject::Another(filter) if accepts_lands(&filter)
                        )
                })
            })
        })
    }

    /// Cycle for life only while staying above five. Keep permanents that cycling would cost.
    #[cold]
    #[inline(never)]
    pub(super) fn can_spare_cycling_cost(&self, ability: &Ability) -> bool {
        use vellum_engine::Number as _;
        use vellum_engine::card::CostAction;
        let mut life_cost = 0;
        for part in ability.cost().parts() {
            match part {
                CostPart::Life(n) => life_cost += i64::from(*n),
                CostPart::Chosen(CostAction::Sacrifice, _) => {
                    // The small benefit of replacing a card in hand does not justify
                    // spending a permanent this policy would otherwise keep in play.
                    return false;
                }
                _ => {}
            }
        }
        self.obs.player(self.me).life().to_i64() - life_cost > 5
    }
}

/// Whether `filter` asks for a land by its card type: "a land", "a basic land", "an artifact
/// land". A cost that asks for a land subtype alone is not recognized.
fn names_lands(filter: &Filter) -> bool {
    match filter {
        Filter::Types(types) => types.intersects(Types::LAND),
        Filter::All(filters) => filters.iter().any(names_lands),
        Filter::AnyOf(filters) => filters.iter().all(names_lands),
        _ => false,
    }
}

/// Whether `a` resolves by searching for a land and putting it onto the battlefield.
fn replaces_land(a: &Ability) -> bool {
    matches!(
        a.body(),
        Behavior::Data(Effect::Search {
            filter,
            found: Found::OntoBattlefield | Found::OntoBattlefieldTapped,
            ..
        }) if names_lands(filter)
    )
}

/// Whether `filter` can accept a land: it names no card type, or names lands.
fn accepts_lands(filter: &Filter) -> bool {
    match filter {
        Filter::Types(types) => types.intersects(Types::LAND),
        Filter::All(filters) => filters.iter().all(accepts_lands),
        Filter::AnyOf(filters) => filters.iter().any(accepts_lands),
        _ => true,
    }
}
