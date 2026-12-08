// Generated from the card store by `just card header`: notes go below the end marker.
//! Wooded Foothills
//! Land
//!
//! {T}, Pay 1 life, Sacrifice this land: Search your library for a Mountain or Forest card, put it
//! onto the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WoodedFoothills
    .abilities(&[Ability::activated(Cost::of_parts(&[
        CostPart::TAP,
        CostPart::Life(1),
        CostPart::SACRIFICE,
    ]))
    .effect(&search(
        you(),
        Filter::AnyOf(&[
            Filter::Subtype(Subtype::Mountain),
            Filter::Subtype(Subtype::Forest),
        ]),
        Found::OntoBattlefield,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Wooded Foothills finds an untapped Forest")
            .battlefield(P0, &[Card::WoodedFoothills])
            .library(P0, &[Card::Mountain, Card::Forest, Card::Swamp])
            .actions(&[
                ME.activates(Card::WoodedFoothills, 0),
                ME.life(19),
                ME.has(Zone::Graveyard, Card::WoodedFoothills, 1),
                Resolve,
                ME.picks_up_to(Card::Forest),
                ME.controls(Card::Forest, 1),
                ME.tapped(Card::Forest, 0),
            ]),
        Scenario::new("A tapped Wooded Foothills cannot be activated")
            .permanents(P0, &[Permanent::new(Card::WoodedFoothills).tapped()])
            .hand(P0, &[Card::Mountain])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}
