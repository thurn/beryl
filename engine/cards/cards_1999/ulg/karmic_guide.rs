// Generated from the card store by `just card header`: notes go below the end marker.
//! Karmic Guide {3}{W}{W}
//! Creature — Angel Spirit, 2/2
//!
//! Flying, protection from black
//! Echo {3}{W}{W} (At the beginning of your upkeep, if this came under your control since the
//! beginning of your last upkeep, sacrifice it unless you pay its echo cost.)
//! When this creature enters, return target creature card from your graveyard to the battlefield.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KarmicGuide
    .keywords(Keywords::FLYING)
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: None,
            modifications: &[Modification::AddProtection(Protection::Colors(
                Colors::BLACK,
            ))],
        }),
        Ability::echo(mana("{3}{W}{W}")),
        when_enters(&return_to_battlefield(target())).target(&TargetSpec::graveyard_card(
            Filter::All(&[creature(), yours()]),
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUIDE: &str = Card::KarmicGuide;
    const BEARS: &str = Card::GrizzlyBears;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Karmic Guide returns a creature card from the graveyard")
            .battlefield(P0, &[Card::Plains; 5])
            .hand(P0, &[GUIDE])
            .graveyard(P0, &[BEARS])
            .actions(&[
                ME.casts(GUIDE),
                Resolve,
                Resolve,
                ME.controls(BEARS, 1),
                ME.controls(GUIDE, 1),
            ]),
        Scenario::new("Karmic Guide stays when echo is paid, and asks only once")
            .battlefield(P0, &[Card::Plains; 10])
            .hand(P0, &[GUIDE])
            .library(P0, &[Card::Island; 5])
            .library(P1, &[Card::Island; 5])
            .actions(&[
                ME.casts(GUIDE),
                Resolve,
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.yes(),
                ME.controls(GUIDE, 1),
                ME.passes(),
                ME.done_attacking(),
                advance_to(5, TurnStep::Upkeep),
                ME.deciding(DecisionKind::Priority, 1),
                ME.controls(GUIDE, 1),
            ]),
        Scenario::new("Karmic Guide is sacrificed when echo is declined; the creature stays")
            .battlefield(P0, &[Card::Plains; 5])
            .hand(P0, &[GUIDE])
            .graveyard(P0, &[BEARS])
            .actions(&[
                ME.casts(GUIDE),
                Resolve,
                Resolve,
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.no(),
                ME.has(Zone::Graveyard, GUIDE, 1),
                ME.controls(BEARS, 1),
            ]),
    ];
}
