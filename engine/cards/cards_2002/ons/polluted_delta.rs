// Generated from the card store by `just card header`: notes go below the end marker.
//! Polluted Delta
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for an Island or Swamp card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PollutedDelta
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Island),
            Filter::Subtype(Subtype::Swamp),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Blood Moon turns Polluted Delta into a Mountain")
            .interaction(&[Card::BloodMoon, Card::LightningBolt])
            .battlefield(P0, &[Card::PollutedDelta])
            .battlefield(P1, &[Card::BloodMoon])
            .hand(P0, &[Card::LightningBolt, Card::Plains])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 3),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.controls(Card::PollutedDelta, 1),
                ME.has(Zone::Graveyard, Card::PollutedDelta, 0),
            ]),
        Scenario::new("Stifle counters Polluted Delta's search")
            .interaction(&[Card::Stifle])
            .battlefield(P0, &[Card::PollutedDelta])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Stifle])
            .library(P0, &[Card::Island, Card::Swamp])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                THEM.casts(Card::Stifle),
                stack(0),
                ME.has(Zone::Graveyard, Card::PollutedDelta, 1),
                ME.controls(Card::Island, 0),
                ME.controls(Card::Swamp, 0),
                ME.life(19),
            ]),
        Scenario::new("Pithing Needle prevents Polluted Delta's search")
            .interaction(&[Card::PithingNeedle])
            .battlefield(P0, &[Card::PollutedDelta, Card::Island])
            .hand(P0, &[Card::PithingNeedle, Card::Plains])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(Card::PollutedDelta),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        Scenario::new("A tapped Polluted Delta cannot be activated")
            .battlefield(P0, &[Card::PollutedDelta])
            .permanents(P0, &[Permanent::new(Card::PollutedDelta).tapped()])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Polluted Delta finds an Island")
            .battlefield(P0, &[Card::PollutedDelta])
            .library(P0, &[Card::Island, Card::Swamp, Card::Forest])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::PollutedDelta, 1),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.controls(Card::Island, 1),
            ]),
        Scenario::new("Polluted Delta finds nothing")
            .battlefield(P0, &[Card::PollutedDelta])
            .library(P0, &[Card::Island, Card::Swamp])
            .actions(&[
                ME.activates(Card::PollutedDelta, 0),
                Resolve,
                ME.done_picking(),
                ME.controls(Card::Island, 0),
                ME.controls(Card::Swamp, 0),
                ME.life(19),
            ]),
    ];
}
