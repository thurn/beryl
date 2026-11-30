// Generated from the card store by `just card header`: notes go below the end marker.
//! Immolating Glare {1}{W}
//! Instant
//!
//! Destroy target attacking creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ImmolatingGlare
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::All(&[
            creature(),
            Filter::Attacking,
        ])))
        .effect(&destroy(target()))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::HUMAN_TOKEN;

    const GLARE: &str = Card::ImmolatingGlare;
    const ADELINE: &str = Card::AdelineResplendentCathar;
    const SKELETONS: &str = Card::DrudgeSkeletons;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Immolating Glare targets declared and entering attackers")
            .interaction(&[ADELINE])
            .battlefield(P0, &[ADELINE, Prop::Flier])
            .battlefield(P1, &[Card::Plains; 4])
            .hand(P1, &[GLARE, GLARE])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ADELINE),
                ME.done_attacking(),
                Resolve,
                // The untapped Adeline and her tapped Human can be targeted. The Flier
                // stayed out of combat.
                ME.passes(),
                THEM.casts(GLARE),
                THEM.deciding(DecisionKind::Target, 2),
                THEM.targets(HUMAN_TOKEN),
                Resolve,
                ME.controls(HUMAN_TOKEN, 0),
                ME.passes(),
                THEM.casts(GLARE),
                ME.has(Zone::Graveyard, ADELINE, 1),
                ME.controls(Prop::Flier, 1),
            ]),
        Scenario::new("Immolating Glare allows its target to regenerate")
            .interaction(&[SKELETONS])
            .battlefield(P0, &[SKELETONS, Card::Swamp])
            .battlefield(P1, &[Card::Plains; 2])
            .hand(P1, &[GLARE])
            .actions(&[
                ME.activates(SKELETONS, 0),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SKELETONS),
                THEM.casts(GLARE),
                THEM.has(Zone::Graveyard, GLARE, 1),
                ME.controls(SKELETONS, 1),
                ME.attacking(SKELETONS, 0),
            ]),
        Scenario::new("Immolating Glare loses a target that regenerates in response")
            .interaction(&[SKELETONS, Card::LightningBolt])
            .battlefield(P0, &[SKELETONS, Card::Swamp, Card::Mountain])
            .hand(P0, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Plains; 2])
            .hand(P1, &[GLARE])
            .actions(&[
                ME.activates(SKELETONS, 0),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SKELETONS),
                ME.passes(),
                THEM.casts(GLARE),
                ME.casts(Card::LightningBolt),
                ME.targets(SKELETONS),
                Resolve,
                ME.controls(SKELETONS, 1),
                ME.attacking(SKELETONS, 0),
                // The Bolt consumed the shield. The Skeletons survive Glare only because
                // regeneration removed them from combat while Glare was on the stack.
                Resolve,
                THEM.has(Zone::Graveyard, GLARE, 1),
                ME.controls(SKELETONS, 1),
            ]),
    ];
}
