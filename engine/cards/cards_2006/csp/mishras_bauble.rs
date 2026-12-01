// Generated from the card store by `just card header`: notes go below the end marker.
//! Mishra's Bauble {0}
//! Artifact
//!
//! {T}, Sacrifice this artifact: Look at the top card of target player's library. Draw a card at
//! the beginning of the next turn's upkeep.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MishrasBauble
    .abilities(&[
        Ability::activated(tap_and_sacrifice())
            .target(&TargetSpec::player())
            .effect(&sequence(&[
                look_at(you(), top_of_library(&target_player(), 1)),
                delay(1),
            ])),
        Ability::triggered(&Trigger::next_turn_step(TurnStep::Upkeep)).effect(&draw(you(), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BAUBLE: &str = Card::MishrasBauble;
    const SETUP: Scenario = Scenario::setup()
        .battlefield(P0, &[BAUBLE])
        .library(P0, &[Card::Island, Card::Plains])
        .library(P1, &[Card::Swamp, Card::Mountain]);

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Notion Thief replaces Mishra's Bauble's delayed draw")
            .interaction(&[Card::NotionThief])
            .battlefield(P0, &[BAUBLE])
            .battlefield(P1, &[Card::NotionThief])
            .library(P0, &[Card::Island, Card::Plains])
            .library(P1, &[Card::Swamp, Card::Mountain])
            .actions(&[
                ME.activates(BAUBLE, 0),
                ME.targets_player(ME),
                Resolve,
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.has_cards(Zone::Hand, 0),
                THEM.has(Zone::Hand, Card::Swamp, 1),
            ]),
        Scenario::new("Mishra's Bauble sees the card Jace put back")
            .interaction(&[Card::JaceTheMindSculptor])
            .battlefield(P0, &[BAUBLE, Card::JaceTheMindSculptor])
            .library(
                P0,
                &[Card::Island, Card::Plains, Card::Forest, Card::Mountain],
            )
            .actions(&[
                ME.activates(Card::JaceTheMindSculptor, 1),
                Resolve,
                ME.picks(Card::Plains),
                ME.picks(Card::Forest),
                ME.activates(BAUBLE, 0),
                ME.targets_player(ME),
                Resolve,
                ME.library_top(&[Card::Forest, Card::Plains, Card::Mountain]),
            ]),
        SETUP
            .titled("Mishra's Bauble looks at your library and draws next upkeep")
            .actions(&[
                ME.activates(BAUBLE, 0),
                ME.targets_player(ME),
                Resolve,
                ME.has(Zone::Graveyard, BAUBLE, 1),
                ME.library_top(&[Card::Island, Card::Plains]),
                advance_to(1, TurnStep::End),
                ME.has_cards(Zone::Hand, 0),
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.has_cards(Zone::Hand, 0),
            ]),
        SETUP
            .titled("Mishra's Bauble looks at the opponent's library and draws for you")
            .actions(&[
                ME.activates(BAUBLE, 0),
                ME.targets_player(THEM),
                Resolve,
                THEM.library_top(&[Card::Swamp, Card::Mountain]),
                ME.has_cards(Zone::Hand, 0),
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
                THEM.has_cards(Zone::Hand, 0),
                THEM.library_top(&[Card::Swamp, Card::Mountain]),
            ]),
        Scenario::new("A tapped Mishra's Bauble cannot be activated")
            .permanents(P0, &[Permanent::new(BAUBLE).tapped()])
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.plays(Card::Island),
                ME.tapped(BAUBLE, 1),
            ]),
    ];
}
