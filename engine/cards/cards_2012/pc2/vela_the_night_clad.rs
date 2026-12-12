// Generated from the card store by `just card header`: notes go below the end marker.
//! Vela the Night-Clad {4}{U}{B}
//! Legendary Creature — Human Wizard, 4/4
//!
//! Intimidate (This creature can't be blocked except by artifact creatures and/or creatures that
//! share a color with it.)
//! Other creatures you control have intimidate.
//! Whenever Vela or another creature you control leaves the battlefield, each opponent loses 1
//! life.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VelaTheNightClad
    .keywords(Keywords::INTIMIDATE)
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::Other(&permanents(creature_you_control())),
            condition: None,
            modifications: &[Modification::AddKeywords(Keywords::INTIMIDATE)],
        }),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Leaves,
            vellum_card::Subject::ThisOr(creature_you_control()),
        ))
        .effect(&lose_life(each_opponent(), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VELA: &str = Card::VelaTheNightClad;

    pub const SCENARIOS: &[Scenario] = &[
        // Intimidate granted to others: a green creature can't be blocked by Prop::Vanilla (not green, not an
        // artifact) and can by an artifact creature: two candidates, the artifact creature and no block.
        Scenario::new("Vela gives other creatures intimidate")
            .battlefield(P0, &[VELA, Prop::GreenCreature])
            .battlefield(P1, &[Prop::Vanilla, Prop::ColorlessCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenCreature),
                ME.answers(DecisionKind::Attacker, Pick::Done),
                THEM.deciding(DecisionKind::Blocker, 2),
            ]),
        // Vela and two other creatures die to Damn: three triggers, three life lost.
        Scenario::new("Vela dying with two other creatures drains three")
            .interaction(&[Card::Damn])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    VELA,
                    Prop::Vanilla,
                    Prop::Flier,
                ],
            )
            .hand(P0, &[Card::Damn])
            .library(P1, &[Card::Island])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Damn,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, VELA),
                ME.chooses(DecisionKind::TriggerOrder, VELA),
                stack(3),
                Resolve,
                Resolve,
                Resolve,
                ME.controls(VELA, 0),
                THEM.life(17),
            ]),
        // An opponent's creature leaving does not trigger it: Prop::Removal returns it to hand.
        Scenario::new("Vela ignores an opponent's creature leaving")
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island, VELA])
            .hand(P0, &[Prop::Removal])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P1, &[Card::Island])
            .actions(&[
                ME.casts(Prop::Removal),
                Resolve,
                THEM.controls(Prop::Vanilla, 0),
                stack(0),
                THEM.life(20),
            ]),
    ];
}
