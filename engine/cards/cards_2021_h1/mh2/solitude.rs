// Generated from the card store by `just card header`: notes go below the end marker.
//! Solitude {3}{W}{W}
//! Creature — Elemental Incarnation, 3/2
//!
//! Flash
//! Lifelink
//! When this creature enters, exile up to one other target creature. That creature's controller
//! gains life equal to its power.
//! Evoke—Exile a white card from your hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Solitude
    .keywords(Keywords::FLASH.union(Keywords::LIFELINK))
    .abilities(&[
        when_enters(&sequence(&[
            exile(target()),
            Effect::GainLife {
                player: controller_of(target()),
                amount: Amount::Power(target()),
            },
        ]))
        .target(&TargetSpec::creature().other().optional()),
        Ability::evoke(),
    ])
    .casting(&[CastingOption::Evoke {
        cost: ManaCost::NONE,
        parts: &[CostPart::exile(
            1,
            Zone::Hand,
            Filter::Colors(Colors::WHITE),
        )],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Solitude cast for mana exiles a creature and its controller gains life")
            .battlefield(P0, &[Card::Plains; 5])
            .hand(P0, &[Card::Solitude])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::Solitude),
                Resolve,
                ME.target_count(1),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.life(22),
                ME.controls(Card::Solitude, 1),
            ]),
        Scenario::new("Solitude evoked exiles a white card and is sacrificed")
            .hand(P0, &[Card::Solitude, Prop::Flier])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Solitude,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.has(Zone::Exile, Prop::Flier, 1),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Solitude),
                ME.target_count(1),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.life(22),
                ME.has(Zone::Graveyard, Card::Solitude, 1),
            ]),
        Scenario::new("Another creature entering does not trigger Solitude's evoke sacrifice")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[Card::Solitude, Prop::Flier, Prop::FlashCreature])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Solitude,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Solitude),
                ME.target_count(1),
                ME.casts(Prop::FlashCreature),
                Resolve,
                stack(2),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Card::Solitude, 1),
            ]),
        Scenario::new("Solitude gives life to the exiled creature's controller")
            .interaction(&[Card::ControlMagic])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::ControlMagic, Card::Solitude])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.casts(Card::Solitude),
                Resolve,
                ME.target_count(1),
                Resolve,
                ME.life(22),
                THEM.life(20),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
            ]),
    ];
}
