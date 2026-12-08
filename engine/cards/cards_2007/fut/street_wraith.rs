// Generated from the card store by `just card header`: notes go below the end marker.
//! Street Wraith {3}{B}{B}
//! Creature — Wraith, 3/4
//!
//! Swampwalk (This creature can't be blocked as long as defending player controls a Swamp.)
//! Cycling—Pay 2 life. (Pay 2 life, Discard this card: Draw a card.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::StreetWraith
    .keywords(Keywords::SWAMPWALK)
    .abilities(&[Ability::cycling_cost(Cost::of_parts(&[
        CostPart::Life(2),
        CostPart::DISCARD,
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const UNBLOCKABLE: &[Action] = &[
        advance_to(1, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.attacks_with(Card::StreetWraith),
        advance_to(1, TurnStep::EndOfCombat),
        THEM.life(17),
    ];

    const fn combat(title: &'static str, defenders: &'static [&'static str]) -> Scenario {
        Scenario::new(title)
            .battlefield(P0, &[Card::StreetWraith, Card::Swamp])
            .battlefield(P1, defenders)
    }

    pub const SCENARIOS: &[Scenario] = &[
        combat(
            "Street Wraith is unblockable against a basic Swamp",
            &[Card::Swamp, Prop::Vanilla],
        )
        .actions(UNBLOCKABLE),
        combat(
            "Street Wraith is unblockable against a nonbasic Swamp",
            &[Card::UndercitySewers, Prop::Vanilla],
        )
        .interaction(&[Card::UndercitySewers])
        .actions(UNBLOCKABLE),
        combat(
            "Street Wraith can be blocked when only its controller has a Swamp",
            &[Card::Island, Prop::Vanilla],
        )
        .actions(&[
            advance_to(1, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.attacks_with(Card::StreetWraith),
            THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
            advance_to(1, TurnStep::EndOfCombat),
            THEM.life(20),
            THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
        ]),
        Scenario::new("Street Wraith pays two life to cycle during upkeep")
            .at(1, P0, TurnStep::Upkeep)
            .hand(P0, &[Card::StreetWraith])
            .library(P0, &[Card::Island])
            .actions(&[
                ME.activates(Card::StreetWraith, 0),
                stack(1),
                ME.life(18),
                ME.has(Zone::Graveyard, Card::StreetWraith, 1),
                ME.has_cards(Zone::Hand, 0),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        Scenario::new("Street Wraith cannot cycle at one life")
            .life(P0, 1)
            .hand(P0, &[Card::StreetWraith, Card::Island])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
