// Generated from the card store by `just card header`: notes go below the end marker.
//! Naturalize {1}{G}
//! Instant
//!
//! Destroy target artifact or enchantment.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Naturalize
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::Types(
            Types::ARTIFACT.union(Types::ENCHANTMENT),
        )))
        .effect(&destroy(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const NATURALIZE: &str = Card::Naturalize;
    const ARTIFACT: &str = Prop::Artifact;
    const ENCHANTMENT: &str = Card::BloodMoon;

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .interaction(&[ENCHANTMENT])
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[NATURALIZE])
            .battlefield(P1, &[ARTIFACT, ENCHANTMENT])
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Naturalize destroys an artifact").actions(&[
            ME.casts(NATURALIZE),
            ME.targets(ARTIFACT),
            Resolve,
            THEM.controls(ARTIFACT, 0),
            THEM.controls(ENCHANTMENT, 1),
        ]),
        setup("Naturalize destroys an enchantment").actions(&[
            ME.casts(NATURALIZE),
            ME.targets(ENCHANTMENT),
            Resolve,
            THEM.controls(ARTIFACT, 1),
            THEM.controls(ENCHANTMENT, 0),
        ]),
        Scenario::new("Naturalize allows its target to regenerate")
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[NATURALIZE])
            .battlefield(P1, &[Card::Ornithopter, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
            .actions(&[
                ME.casts(NATURALIZE),
                THEM.casts(Prop::Regeneration),
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
    ];
}
