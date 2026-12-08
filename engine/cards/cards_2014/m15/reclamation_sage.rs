// Generated from the card store by `just card header`: notes go below the end marker.
//! Reclamation Sage {2}{G}
//! Creature — Elf Shaman, 2/1
//!
//! When this creature enters, you may destroy target artifact or enchantment.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ReclamationSage
    .abilities(&[Ability::triggered(&Trigger::ENTERS)
        .target(&TargetSpec::permanent(Filter::Types(
            Types::ARTIFACT.union(Types::ENCHANTMENT),
        )))
        .effect(&may(you(), &destroy(target())))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SAGE: &str = Card::ReclamationSage;
    const ARTIFACT: &str = Prop::Artifact;
    const ENCHANTMENT: &str = Card::BloodMoon;

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::Forest; 3])
            .hand(P0, &[SAGE])
    }

    const fn two_targets(name: &'static str) -> Scenario {
        setup(name)
            .interaction(&[ENCHANTMENT])
            .battlefield(P1, &[ARTIFACT, ENCHANTMENT])
    }

    pub const SCENARIOS: &[Scenario] = &[
        two_targets("Reclamation Sage destroys an artifact").actions(&[
            ME.casts(SAGE),
            Resolve,
            ME.targets(ARTIFACT),
            Resolve,
            ME.yes(),
            THEM.has(Zone::Graveyard, ARTIFACT, 1),
            THEM.controls(ENCHANTMENT, 1),
        ]),
        two_targets("Reclamation Sage destroys an enchantment").actions(&[
            ME.casts(SAGE),
            Resolve,
            ME.targets(ENCHANTMENT),
            Resolve,
            ME.yes(),
            THEM.controls(ARTIFACT, 1),
            THEM.has(Zone::Graveyard, ENCHANTMENT, 1),
        ]),
        two_targets("Reclamation Sage can leave its chosen artifact intact").actions(&[
            ME.casts(SAGE),
            Resolve,
            ME.targets(ARTIFACT),
            stack(1),
            Resolve,
            ME.no(),
            THEM.controls(ARTIFACT, 1),
            THEM.controls(ENCHANTMENT, 1),
        ]),
        setup("Reclamation Sage enters with no artifact or enchantment to target")
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[ME.casts(SAGE), Resolve, ME.controls(SAGE, 1), stack(0)]),
        setup("Reclamation Sage allows the chosen artifact creature to regenerate")
            // A land drop holds priority after the trigger, before Ornithopter can untap.
            .hand(P0, &[SAGE, Prop::Regeneration, Card::Forest])
            .battlefield(
                P0,
                &[Card::Forest, Card::Forest, Card::Forest, Card::Plains],
            )
            .battlefield(P1, &[Card::Ornithopter, ARTIFACT])
            .actions(&[
                ME.casts(Prop::Regeneration),
                Resolve,
                ME.casts(SAGE),
                Resolve,
                ME.targets(Card::Ornithopter),
                Resolve,
                ME.yes(),
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
    ];
}
