// Generated from the card store by `just card header`: notes go below the end marker.
//! Doomsday {B}{B}{B}
//! Sorcery
//!
//! Search your library and graveyard for five cards and exile the rest. Put the chosen cards on top
//! of your library in any order. You lose half your life, rounded up.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Doomsday
    .abilities(&[Ability::spell().effect(&sequence(&[
        choose_cards(
            you(),
            Objects::CardsIn {
                players: &Players::You,
                zones: &[Zone::Library, Zone::Graveyard],
            },
            5,
        ),
        put_into_library(those(), LibraryPosition::TopAnyOrder),
        exile(except_those(&Objects::CardsIn {
            players: &Players::You,
            zones: &[Zone::Library, Zone::Graveyard],
        })),
        Effect::LoseLife {
            player: you(),
            amount: Amount::Half {
                of: &Amount::Life(Players::You),
                round_up: true,
            },
        },
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // Three cards in the graveyard and ten in the library: thirteen cards, six different ones. The five
        // chosen, two from the library and three from the graveyard, go on top in the order
        // given, the eight Islands are exiled, and 20 life halves to 10.
        Scenario::new("Doomsday keeps five cards from library and graveyard and exiles the rest")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[Card::Doomsday])
            .graveyard(P0, &[Card::Counterspell, Prop::Sorcery, Card::Plains])
            .library(
                P0,
                &[
                    Card::Tundra,
                    Prop::Artifact,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(Card::Doomsday),
                Resolve,
                ME.deciding(DecisionKind::ChooseObject, 6),
                ME.picks(Card::Counterspell),
                ME.picks(Prop::Sorcery),
                ME.picks(Card::Plains),
                ME.picks(Card::Tundra),
                ME.picks(Prop::Artifact),
                ME.picks(Prop::Artifact),
                ME.picks(Card::Tundra),
                ME.picks(Card::Plains),
                ME.picks(Prop::Sorcery),
                ME.library_top(&[
                    Prop::Artifact,
                    Card::Tundra,
                    Card::Plains,
                    Prop::Sorcery,
                    Card::Counterspell,
                ]),
                ME.has_cards(Zone::Library, 5),
                ME.has_cards(Zone::Graveyard, 1),
                ME.has(Zone::Exile, Card::Island, 8),
                ME.life(10),
            ]),
        // Fewer than five cards: all four are chosen without a question, so none is exiled
        // and the opponent's cards are untouched. 15 life halves to 7, rounded up.
        Scenario::new("Doomsday with fewer than five cards keeps them all and halves odd life up")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[Card::Doomsday])
            .life(P0, 15)
            .graveyard(P0, &[Card::Counterspell, Card::Plains])
            .library(P0, &[Card::Tundra, Prop::Artifact])
            .graveyard(P1, &[Card::Island])
            .library(P1, &[Card::Plains, Card::Tundra])
            .actions(&[
                ME.casts(Card::Doomsday),
                Resolve,
                ME.picks(Card::Plains),
                ME.picks(Card::Tundra),
                ME.picks(Card::Counterspell),
                ME.has_cards(Zone::Library, 4),
                ME.has(Zone::Graveyard, Card::Doomsday, 1),
                ME.has_cards(Zone::Exile, 0),
                THEM.has_cards(Zone::Graveyard, 1),
                ME.life(7),
            ]),
    ];
}
