// Generated from the card store by `just card header`: notes go below the end marker.
//! Krosan Grip {2}{G}
//! Instant
//!
//! Split second (As long as this spell is on the stack, players can't cast spells or activate
//! abilities that aren't mana abilities.)
//! Destroy target artifact or enchantment.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KrosanGrip
    .abilities(&[
        Ability::split_second(),
        Ability::spell()
            .target(&TargetSpec::permanent(Filter::Types(
                Types::ARTIFACT.union(Types::ENCHANTMENT),
            )))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GRIP: &str = Card::KrosanGrip;

    pub const SCENARIOS: &[Scenario] = &[
        // A shield made before Grip is cast still works: Grip lets its target regenerate.
        Scenario::new("Krosan Grip allows its target to regenerate")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[GRIP])
            .battlefield(P1, &[Card::Ornithopter, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
            .actions(&[
                THEM.casts(Prop::Regeneration),
                Resolve,
                THEM.passes(),
                // Grip resolves at once: no player may respond to it.
                ME.casts(GRIP),
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
    ];
}
