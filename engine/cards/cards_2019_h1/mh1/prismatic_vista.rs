// Generated from the card store by `just card header`: notes go below the end marker.
//! Prismatic Vista
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a basic land card, put it onto the
//! battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PrismaticVista
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::All(&[Filter::Supertypes(Supertypes::BASIC), land()]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::PrismaticVista;

    const fn with_land(name: &'static str) -> Scenario {
        Scenario::new(name).battlefield(P0, &[LAND])
    }

    pub const SCENARIOS: &[Scenario] = &[
        with_land("Prismatic Vista can find a Plains but cannot find dual lands")
            .interaction(&[Card::Plateau, Card::VolcanicIsland])
            .library(
                P0,
                &[
                    Card::Plains,
                    Prop::NonbasicLand,
                    Card::Plateau,
                    Card::VolcanicIsland,
                ],
            )
            .actions(&[
                ME.activates(LAND, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, LAND, 1),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 2),
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                ME.tapped(Card::Plains, 0),
            ]),
        with_land("Prismatic Vista finds an Island")
            .library(P0, &[Card::Island, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.controls(Card::Island, 1),
                ME.tapped(Card::Island, 0),
            ]),
        with_land("Prismatic Vista finds a Mountain")
            .library(P0, &[Card::Plains, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.controls(Card::Mountain, 1),
                ME.tapped(Card::Mountain, 0),
            ]),
        Scenario::new("A tapped Prismatic Vista cannot search")
            .permanents(P0, &[Permanent::new(LAND).tapped()])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.tapped(LAND, 1), ME.deciding(DecisionKind::Priority, 2)]),
        with_land("Prismatic Vista can fail to find an eligible land")
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.done_picking(),
                ME.controls(Card::Plains, 0),
                ME.controls(Card::Island, 0),
                ME.life(19),
            ]),
        with_land("Stifle counters Prismatic Vista's search")
            .interaction(&[Card::Stifle])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Stifle])
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                ME.activates(LAND, 0),
                THEM.casts(Card::Stifle),
                stack(0),
                ME.has(Zone::Graveyard, LAND, 1),
                ME.controls(Card::Plains, 0),
                ME.controls(Card::Island, 0),
                ME.life(19),
            ]),
        with_land("Blood Moon turns Prismatic Vista into a Mountain")
            .interaction(&[Card::BloodMoon, Card::LightningBolt])
            .battlefield(P1, &[Card::BloodMoon])
            .hand(P0, &[Card::LightningBolt, Card::Plains])
            .actions(&[
                ME.has_subtype(LAND, Subtype::Mountain, true),
                ME.deciding(DecisionKind::Priority, 3),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(17),
                ME.controls(LAND, 1),
            ]),
    ];
}
