// Generated from the card store by `just card header`: notes go below the end marker.
//! Bloodstained Mire
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Swamp or Mountain card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BloodstainedMire
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Swamp),
            Filter::Subtype(Subtype::Mountain),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Bloodstained Mire finds Shadowy Backstreet as a Swamp")
            .interaction(&[Card::ShadowyBackstreet])
            .battlefield(P0, &[Card::BloodstainedMire])
            .library(P0, &[Card::ShadowyBackstreet, Card::Forest])
            .actions(&[
                ME.activates(Card::BloodstainedMire, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::BloodstainedMire, 1),
                Resolve,
                ME.picks_up_to(Card::ShadowyBackstreet),
                ME.controls(Card::ShadowyBackstreet, 1),
                ME.tapped(Card::ShadowyBackstreet, 1),
                Resolve,
                ME.picks_up_to(Card::Forest),
                ME.has(Zone::Graveyard, Card::Forest, 1),
            ]),
        Scenario::new("Bloodstained Mire finds a Mountain")
            .battlefield(P0, &[Card::BloodstainedMire])
            .library(P0, &[Card::Mountain, Card::Forest])
            .actions(&[
                ME.activates(Card::BloodstainedMire, 0),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.controls(Card::Mountain, 1),
            ]),
        Scenario::new("A tapped Bloodstained Mire cannot be activated")
            .permanents(P0, &[Permanent::new(Card::BloodstainedMire).tapped()])
            .hand(P0, &[Card::Swamp])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
