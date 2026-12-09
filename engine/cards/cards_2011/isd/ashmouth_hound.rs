// Generated from the card store by `just card header`: notes go below the end marker.
//! Ashmouth Hound {1}{R}
//! Creature — Elemental Dog, 2/1
//!
//! Whenever this creature blocks or becomes blocked by a creature, this creature deals 1 damage to
//! that creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AshmouthHound
    .abilities(&[Ability::triggered(
        &const { Trigger::blocks_or_becomes_blocked_by(&Filter::Types(Types::CREATURE)) },
    )
    .effect(&Effect::DealDamage {
        to: Recipients::Permanents(Objects::TriggeredOn),
        amount: Amount::Fixed(1),
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HOUND: &str = Card::AshmouthHound;

    pub const SCENARIOS: &[Scenario] = &[
        // Blocked by two creatures, the ability triggers once for each: 1 damage to each.
        Scenario::new("Ashmouth Hound blocked by two creatures deals 1 damage to each")
            .battlefield(P0, &[HOUND])
            .battlefield(P1, &[Prop::Vanilla, Prop::GreenCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(HOUND),
                Action::choose(P1, DecisionKind::Blocker, Prop::Vanilla),
                Action::choose(P1, DecisionKind::Blocker, Prop::GreenCreature),
                ME.chooses(DecisionKind::TriggerOrder, HOUND),
                stack(2),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.controls(Prop::GreenCreature, 1),
                advance_to(1, TurnStep::EndOfCombat),
                ME.has(Zone::Graveyard, HOUND, 1),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
    ];
}
