// Generated from the card store by `just card header`: notes go below the end marker.
//! Shelldock Isle
//! Land
//!
//! Hideaway 4 (When this land enters, look at the top four cards of your library, exile one face
//! down, then put the rest on the bottom in a random order.)
//! This land enters tapped.
//! {T}: Add {U}.
//! {U}, {T}: You may play the exiled card without paying its mana cost if a library has twenty or
//! fewer cards in it.
// End of the generated card header.

use crate::prelude::*;

/// "The number of cards in your library", read for each player in their place.
const LIBRARY_SIZE: Amount = Amount::Count(&library_of(&Players::You));

/// "A library has twenty or fewer cards in it": whichever library is smallest.
const A_LIBRARY_HAS_TWENTY_OR_FEWER: Condition = Condition::Compare(
    Amount::Fewest(Players::EachPlayer, &LIBRARY_SIZE),
    Comparison::AtMost,
    Amount::Fixed(20),
);

pub static CARD: CardDef = Printed::ShelldockIsle
    .abilities(&[
        Ability::hideaway(4),
        Ability::replacing(&Replacement::ENTERS_TAPPED),
        Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
        Ability::activated(Cost::of(mana("{U}"), &[CostPart::TAP])).effect(&if_then(
            A_LIBRARY_HAS_TWENTY_OR_FEWER,
            &may_play_free(you(), Objects::ExiledWithThis),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ISLE: &str = Card::ShelldockIsle;

    pub const SCENARIOS: &[Scenario] = &[
        // Hideaway 4 looks at four cards: the fifth is the library's top afterwards.
        Scenario::new("Hideaway looks at the top four cards and leaves the fifth on top")
            .hand(P0, &[ISLE])
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Island,
                    Card::Plains,
                ],
            )
            .actions(&[
                ME.plays(ISLE),
                Resolve,
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                ME.library_top(&[Card::Island]),
            ]),
        // A land hidden away is played, not cast, and uses the turn's land play.
        Scenario::new("The hidden land is played during its controller's turn")
            .hand(P0, &[ISLE])
            .battlefield(P0, &[Card::Island])
            .library(
                P0,
                &[
                    Card::Island,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(P1, &[Card::Plains; 20])
            .actions(&[
                ME.plays(ISLE),
                Resolve,
                ME.picks(Card::Island),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(ISLE, 3),
                Resolve,
                ME.chooses(DecisionKind::CastOffer, Card::Island),
                ME.controls(Card::Island, 2),
                ME.has(Zone::Exile, Card::Island, 0),
            ]),
        // With twenty-one cards in every library as the ability resolves, it does nothing:
        // hideaway and a draw take two from the first player's twenty-three.
        Scenario::new("With more than twenty cards in every library nothing is played")
            .hand(P0, &[ISLE])
            .battlefield(P0, &[Card::Island])
            .library(P0, &[Card::Plains; 23])
            .library(P1, &[Card::Plains; 22])
            .actions(&[
                ME.plays(ISLE),
                // Four alike Plains ask nothing.
                Resolve,
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(ISLE, 3),
                Resolve,
                ME.has(Zone::Exile, Card::Plains, 1),
                ME.controls(Card::Plains, 0),
            ]),
    ];
}
