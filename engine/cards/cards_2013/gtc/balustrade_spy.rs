// Generated from the card store by `just card header`: notes go below the end marker.
//! Balustrade Spy {3}{B}
//! Creature — Vampire Rogue, 2/3
//!
//! Flying
//! When this creature enters, target player reveals cards from the top of their library until they
//! reveal a land card, then puts those cards into their graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BalustradeSpy
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::triggered(&Trigger::ENTERS)
        .target(&TargetSpec::player())
        .effect(&sequence(&[
            reveal_until(target_player(), land()),
            put_into_graveyard(those()),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPY: &str = Card::BalustradeSpy;

    /// P0 casts Balustrade Spy with four Swamps and targets P1, whose library is `library`.
    const fn spy(name: &'static str, library: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P0, &[SPY])
            .library(P1, library)
    }

    pub const SCENARIOS: &[Scenario] = &[
        spy(
            "Balustrade Spy puts every card down to the first land into the graveyard",
            &[
                Prop::Vanilla,
                Prop::Vanilla,
                Card::Plains,
                Prop::Vanilla,
                Card::Island,
            ],
        )
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            THEM.has(Zone::Graveyard, Prop::Vanilla, 2),
            THEM.has(Zone::Graveyard, Card::Plains, 1),
            THEM.has_cards(Zone::Graveyard, 3),
            THEM.library_top(&[Prop::Vanilla, Card::Island]),
        ]),
        spy(
            "Balustrade Spy puts a library with no land into the graveyard",
            &[Prop::Vanilla, Prop::Vanilla, Prop::Vanilla],
        )
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            THEM.has(Zone::Graveyard, Prop::Vanilla, 3),
            THEM.has_cards(Zone::Library, 0),
        ]),
        spy(
            "Balustrade Spy can target its own controller",
            &[Card::Island],
        )
        .library(P0, &[Prop::Vanilla, Card::Plains, Card::Island])
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(ME),
            Resolve,
            ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ME.has(Zone::Graveyard, Card::Plains, 1),
            THEM.has_cards(Zone::Library, 1),
        ]),
        // Each Narcomoeba was put into its owner's graveyard from the library, so each
        // triggers; the two may enter one after the other.
        spy(
            "Balustrade Spy on a library with no land and two Narcomoebas triggers both",
            &[Prop::Vanilla, Card::Narcomoeba, Card::Narcomoeba],
        )
        .interaction(&[Card::Narcomoeba])
        // The Plains keeps P0's main phase a decision, so the game does not go on to
        // P1's draw from the emptied library.
        .hand(P0, &[SPY, Card::Plains])
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            Resolve,
            THEM.yes(),
            THEM.controls(Card::Narcomoeba, 1),
            stack(1),
            Resolve,
            THEM.yes(),
            THEM.controls(Card::Narcomoeba, 2),
            THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
        ]),
        // Under Rest in Peace the cards are exiled instead, so nothing is put into a graveyard.
        spy(
            "Balustrade Spy under Rest in Peace triggers neither Narcomoeba",
            &[Prop::Vanilla, Card::Narcomoeba, Card::Narcomoeba],
        )
        .interaction(&[Card::Narcomoeba, Card::RestInPeace])
        .battlefield(P1, &[Card::RestInPeace])
        .actions(&[
            ME.casts(SPY),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            stack(0),
            THEM.controls(Card::Narcomoeba, 0),
            THEM.has(Zone::Exile, Card::Narcomoeba, 2),
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
        ]),
    ];
}
