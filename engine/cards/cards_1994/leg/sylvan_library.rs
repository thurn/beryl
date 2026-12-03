// Generated from the card store by `just card header`: notes go below the end marker.
//! Sylvan Library {1}{G}
//! Enchantment
//!
//! At the beginning of your draw step, you may draw two additional cards. If you do, choose two
//! cards in your hand drawn this turn. For each of those cards, pay 4 life or put the card on top
//! of your library.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SylvanLibrary
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::Draw, Players::You)).effect(&sequence(&[
            may(you(), &draw(you(), 2)),
            if_then(
                Condition::Did,
                &sequence(&[
                    choose_cards_among(you(), Objects::DrawnThisTurn(&Players::You), 2),
                    for_each_object(
                        those(),
                        &unless(
                            &put_into_library(Objects::Each, LibraryPosition::Top),
                            you(),
                            Cost::part(&CostPart::Life(4)),
                        ),
                    ),
                ]),
            ),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LIBRARY: &str = Card::SylvanLibrary;

    pub const SCENARIOS: &[Scenario] = &[
        // The turn's draw and two more make three cards drawn this turn. Two of them are
        // chosen, the Plains drawn for the turn is not, and each chosen card is asked about
        // on its own: one goes back on top for free and the other stays for 4 life.
        Scenario::new("Sylvan Library: one card back, one kept for 4 life")
            .battlefield(P0, &[LIBRARY])
            .library(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Forest,
                    Card::Swamp,
                    Card::Mountain,
                ],
            )
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.no(),
                ME.yes(),
                ME.life(16),
                ME.has_cards(Zone::Hand, 2),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.has_cards(Zone::Library, 3),
            ]),
        // Both chosen cards are kept: 8 life for the two.
        Scenario::new("Sylvan Library: both cards kept for 8 life")
            .battlefield(P0, &[LIBRARY])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest, Card::Swamp])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.yes(),
                ME.deciding(DecisionKind::ChooseObject, 3),
                ME.picks(Card::Island),
                ME.picks(Card::Forest),
                ME.yes(),
                ME.yes(),
                ME.life(12),
                ME.has_cards(Zone::Hand, 3),
                ME.library_top(&[Card::Swamp]),
            ]),
        Scenario::new("Sylvan Library: declined")
            .battlefield(P0, &[LIBRARY])
            .library(P0, &[Card::Plains, Card::Island, Card::Forest])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(3, TurnStep::Draw),
                Resolve,
                ME.no(),
                ME.has_cards(Zone::Hand, 1),
                ME.life(20),
            ]),
    ];
}
