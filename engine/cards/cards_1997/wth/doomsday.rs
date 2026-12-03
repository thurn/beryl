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
        // Doomsday's pile is five cards in the order chosen, and Brainstorm draws from the top, so
        // the three cards it draws are the first three of that order: the Instant, the Sorcery and
        // the Artifact. Brainstorm then puts the Artifact and the Sorcery back, the Sorcery last
        // and so on top.
        Scenario::new("Doomsday then Brainstorm draws the top three cards in the order chosen")
            .interaction(&[Card::Brainstorm])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Island])
            .hand(P0, &[Card::Doomsday, Card::Brainstorm])
            .library(
                P0,
                &[
                    Prop::Artifact,
                    Prop::Flier,
                    Prop::Vanilla,
                    Prop::Instant,
                    Prop::Sorcery,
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
                ME.picks(Prop::Artifact),
                ME.picks(Prop::Flier),
                ME.picks(Prop::Vanilla),
                ME.picks(Prop::Instant),
                ME.picks(Prop::Sorcery),
                ME.picks(Prop::Instant),
                ME.picks(Prop::Sorcery),
                ME.picks(Prop::Artifact),
                ME.picks(Prop::Flier),
                ME.library_top(&[
                    Prop::Instant,
                    Prop::Sorcery,
                    Prop::Artifact,
                    Prop::Flier,
                    Prop::Vanilla,
                ]),
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.has(Zone::Hand, Prop::Instant, 1),
                ME.has(Zone::Hand, Prop::Sorcery, 1),
                ME.has(Zone::Hand, Prop::Artifact, 1),
                ME.has_cards(Zone::Hand, 3),
                ME.picks(Prop::Artifact),
                ME.picks(Prop::Sorcery),
                ME.library_top(&[Prop::Sorcery, Prop::Artifact, Prop::Flier, Prop::Vanilla]),
                ME.has(Zone::Hand, Prop::Instant, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
        // The opponent's Leyline of the Void exiles Doomsday's controller's cards that would go to
        // their graveyard, but the cards Doomsday puts into the library never go there: the two
        // chosen from the graveyard reach the library, and the three Islands left over and Doomsday
        // itself are exiled.
        Scenario::new("Doomsday with the opponent's Leyline of the Void keeps the chosen cards")
            .interaction(&[Card::LeylineOfTheVoid])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P0, &[Card::Doomsday])
            .graveyard(P0, &[Card::Counterspell, Card::Plains])
            .library(
                P0,
                &[
                    Prop::Artifact,
                    Card::Tundra,
                    Prop::Flier,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[Card::LeylineOfTheVoid])
            .actions(&[
                ME.casts(Card::Doomsday),
                Resolve,
                ME.picks(Card::Counterspell),
                ME.picks(Card::Plains),
                ME.picks(Prop::Artifact),
                ME.picks(Card::Tundra),
                ME.picks(Prop::Flier),
                ME.picks(Card::Counterspell),
                ME.picks(Card::Plains),
                ME.picks(Prop::Artifact),
                ME.picks(Card::Tundra),
                ME.library_top(&[
                    Card::Counterspell,
                    Card::Plains,
                    Prop::Artifact,
                    Card::Tundra,
                    Prop::Flier,
                ]),
                ME.has_cards(Zone::Library, 5),
                ME.has_cards(Zone::Graveyard, 0),
                ME.has(Zone::Exile, Card::Island, 3),
                ME.has(Zone::Exile, Card::Doomsday, 1),
                ME.life(10),
            ]),
    ];
}
