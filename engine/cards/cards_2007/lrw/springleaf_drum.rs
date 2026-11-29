// Generated from the card store by `just card header`: notes go below the end marker.
//! Springleaf Drum {1}
//! Artifact
//!
//! {T}, Tap an untapped creature you control: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;
use beryl_card::cost::{Chosen, Measure};

pub static CARD: CardDef = Printed::SpringleafDrum
    .abilities(&[Ability::mana(
        Cost::of_parts(&[
            CostPart::TAP,
            CostPart::Chosen(
                CostAction::Tap,
                Chosen {
                    zone: Zone::Battlefield,
                    filter: Filter::Types(Types::CREATURE),
                    other: false,
                    measure: Measure::Count(1),
                },
            ),
        ]),
        ManaSet::any_color(1),
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("The Drum and a creature tap for mana")
        .battlefield(P0, &[Card::SpringleafDrum, Prop::Vanilla])
        .actions(&[
            ME.activates(Card::SpringleafDrum, 0),
            ME.chooses_color(Colors::BLUE),
            ME.tapped(Card::SpringleafDrum, 1),
            ME.tapped(Prop::Vanilla, 1),
        ])];
}
