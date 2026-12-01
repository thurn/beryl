// Generated from the card store by `just card header`: notes go below the end marker.
//! Grief {2}{B}{B}
//! Creature — Elemental Incarnation, 3/2
//!
//! Menace
//! When this creature enters, target opponent reveals their hand. You choose a nonland card from
//! it. That player discards that card.
//! Evoke—Exile a black card from your hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Grief
    .keywords(Keywords::MENACE)
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS)
            .target(&TargetSpec::opponent())
            .effect(&sequence(&[
                reveal(hand_of(&target_player())),
                choose(
                    you(),
                    cards_in(Zone::Hand, &target_player(), nonland()),
                    Prompt::new(Purpose::Choose).most(1),
                ),
                discard_cards(those()),
            ])),
        Ability::evoke(),
    ])
    .casting(&[CastingOption::Evoke {
        cost: ManaCost::NONE,
        parts: &[CostPart::exile(
            1,
            Zone::Hand,
            Filter::Colors(Colors::BLACK),
        )],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Stifle counters the sacrifice trigger of evoked Grief")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::Grief, Prop::FlashCreature, Card::Stifle])
            .hand(P1, &[Card::Island])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Grief,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Action::order_trigger(P0, Card::Grief, 1),
                Resolve,
                ME.casts(Card::Stifle),
                Resolve,
                ME.controls(Card::Grief, 1),
            ]),
        Scenario::new("Grief cast for mana chooses a nonland from a revealed hand")
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P0, &[Card::Grief])
            .hand(P1, &[Card::Island, Prop::Flier, Prop::Vanilla])
            .actions(&[
                ME.casts(Card::Grief),
                Resolve,
                Resolve,
                ME.picks(Prop::Flier),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.has(Zone::Hand, Card::Island, 2),
                ME.controls(Card::Grief, 1),
            ]),
        Scenario::new("Grief evoked exiles a black card and is sacrificed")
            .hand(P0, &[Card::Grief, Prop::FlashCreature])
            .hand(P1, &[Card::Island, Prop::Vanilla])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Grief,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.has(Zone::Exile, Prop::FlashCreature, 1),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Grief),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Card::Grief, 1),
            ]),
        Scenario::new("Another creature entering does not trigger Grief's evoke sacrifice")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[Card::Grief, Prop::FlashCreature, Prop::FlashCreature])
            .hand(P1, &[Card::Island])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Grief,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Grief),
                ME.casts(Prop::FlashCreature),
                Resolve,
                stack(2),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Card::Grief, 1),
            ]),
    ];
}
