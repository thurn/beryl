// Generated from the card store by `just card header`: notes go below the end marker.
//! Dark Matter Manipulator {B}
//! Creature — Human Warlock, 1/2
//!
//! When this creature enters, mill three cards.
//! This creature gets +2/+0 for every seven cards in your graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DarkMatterManipulator
    .abilities(&[
        when_enters(&mill(you(), 3)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::ModifyPtBy(
                &Amount::Times(
                    2,
                    &Amount::DividedBy {
                        of: &Amount::Count(&graveyard_of(&you())),
                        by: 7,
                    },
                ),
                &Amount::Fixed(0),
            )],
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MANIPULATOR: &str = Card::DarkMatterManipulator;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Manipulator reaches seven graveyard cards when its mill resolves")
            .battlefield(P0, &[Card::Swamp])
            .graveyard(P0, &[Card::Island; 4])
            .library(P0, &[Card::Island; 4])
            .hand(P0, &[MANIPULATOR])
            .actions(&[
                ME.casts(MANIPULATOR),
                Resolve,
                ME.pt(MANIPULATOR, 1, 2),
                Resolve,
                ME.has_cards(Zone::Graveyard, 7),
                ME.pt(MANIPULATOR, 3, 2),
            ]),
        Scenario::new("Manipulator loses power when Hogaak delves below seven graveyard cards")
            .interaction(&[Card::HogaakArisenNecropolis])
            .battlefield(P0, &[MANIPULATOR, Prop::GreenCreature])
            .graveyard(P0, &[Card::Island; 7])
            .hand(P0, &[Card::HogaakArisenNecropolis])
            .actions(&[
                ME.pt(MANIPULATOR, 3, 2),
                ME.casts(Card::HogaakArisenNecropolis),
                ME.chooses(DecisionKind::ManaPayment, Prop::GreenCreature),
                Resolve,
                ME.has_cards(Zone::Graveyard, 2),
                ME.pt(MANIPULATOR, 1, 2),
            ]),
        Scenario::new("Manipulator mills three cards without reaching the first threshold")
            .battlefield(P0, &[Card::Swamp])
            .library(P0, &[Card::Island; 4])
            .hand(P0, &[MANIPULATOR])
            .actions(&[
                ME.casts(MANIPULATOR),
                Resolve,
                ME.pt(MANIPULATOR, 1, 2),
                Resolve,
                ME.has(Zone::Graveyard, Card::Island, 3),
                ME.pt(MANIPULATOR, 1, 2),
            ]),
        Scenario::new("Manipulator has one power at six cards")
            .battlefield(P0, &[MANIPULATOR])
            .graveyard(P0, &[Card::Island; 6])
            .actions(&[ME.pt(MANIPULATOR, 1, 2)]),
        Scenario::new("Manipulator has three power at thirteen cards")
            .battlefield(P0, &[MANIPULATOR])
            .graveyard(P0, &[Card::Island; 13])
            .actions(&[ME.pt(MANIPULATOR, 3, 2)]),
        Scenario::new("Manipulator loses power when delve drops the graveyard below fourteen")
            .interaction(&[Card::HogaakArisenNecropolis])
            .battlefield(P0, &[MANIPULATOR, Prop::GreenCreature])
            .graveyard(P0, &[Card::Island; 14])
            .hand(P0, &[Card::HogaakArisenNecropolis])
            .actions(&[
                ME.pt(MANIPULATOR, 5, 2),
                ME.casts(Card::HogaakArisenNecropolis),
                ME.chooses(DecisionKind::ManaPayment, Prop::GreenCreature),
                Resolve,
                ME.has(Zone::Exile, Card::Island, 5),
                ME.pt(MANIPULATOR, 3, 2),
            ]),
    ];
}
