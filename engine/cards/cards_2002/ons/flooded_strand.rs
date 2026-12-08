// Generated from the card store by `just card header`: notes go below the end marker.
//! Flooded Strand
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Plains or Island card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FloodedStrand
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Plains),
            Filter::Subtype(Subtype::Island),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LAND: &str = Card::FloodedStrand;

    const fn with_land(name: &'static str) -> Scenario {
        Scenario::new(name).battlefield(P0, &[LAND])
    }

    pub const SCENARIOS: &[Scenario] = &[
        with_land("Flooded Strand finds a Plains")
            .library(P0, &[Card::Plains, Card::Island, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, LAND, 1),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
                ME.tapped(Card::Plains, 0),
            ]),
        with_land("Flooded Strand finds an Island")
            .library(P0, &[Card::Island, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Card::Island),
                ME.controls(Card::Island, 1),
                ME.tapped(Card::Island, 0),
            ]),
        with_land("Flooded Strand finds a nonbasic Plains Island")
            .library(P0, &[Prop::NonbasicLand, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Prop::NonbasicLand),
                ME.controls(Prop::NonbasicLand, 1),
                ME.tapped(Prop::NonbasicLand, 0),
            ]),
        with_land("Flooded Strand finds Plateau")
            .interaction(&[Card::Plateau])
            .library(P0, &[Card::Plateau, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Card::Plateau),
                ME.controls(Card::Plateau, 1),
                ME.tapped(Card::Plateau, 0),
            ]),
        with_land("Flooded Strand finds Volcanic Island")
            .interaction(&[Card::VolcanicIsland])
            .library(P0, &[Card::VolcanicIsland, Card::Mountain])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.picks_up_to(Card::VolcanicIsland),
                ME.controls(Card::VolcanicIsland, 1),
                ME.tapped(Card::VolcanicIsland, 0),
            ]),
        Scenario::new("A tapped Flooded Strand cannot search")
            .permanents(P0, &[Permanent::new(LAND).tapped()])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.tapped(LAND, 1), ME.deciding(DecisionKind::Priority, 2)]),
        with_land("Flooded Strand can fail to find an eligible land")
            .library(P0, &[Card::Plains, Card::Island])
            .actions(&[
                ME.activates(LAND, 0),
                Resolve,
                ME.done_picking(),
                ME.controls(Card::Plains, 0),
                ME.controls(Card::Island, 0),
                ME.life(19),
            ]),
        with_land("Stifle counters Flooded Strand's search")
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
        with_land("Blood Moon turns Flooded Strand into a Mountain")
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
        Scenario::new("Pithing Needle prevents Flooded Strand's search")
            .interaction(&[Card::PithingNeedle])
            .battlefield(P0, &[LAND, Card::Island])
            .hand(P0, &[Card::PithingNeedle, Card::Plains])
            .actions(&[
                ME.casts(Card::PithingNeedle),
                Resolve,
                ME.names(LAND),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}
