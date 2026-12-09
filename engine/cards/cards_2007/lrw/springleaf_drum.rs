// Generated from the card store by `just card header`: notes go below the end marker.
//! Springleaf Drum {1}
//! Artifact
//!
//! {T}, Tap an untapped creature you control: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::cost::{Chosen, Measure};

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

    pub const SCENARIOS: &[Scenario] = &[
        // CR 601.2h requires each cost to be paid; a tapped Myr cannot pay both tap costs.
        Scenario::new("Gold Myr cannot tap for itself and the Drum")
            .interaction(&[Card::GoldMyr, Card::WhiteKnight])
            .battlefield(P0, &[Card::SpringleafDrum, Card::GoldMyr])
            .hand(P0, &[Card::WhiteKnight, Card::Island])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 3),
                ME.has(Zone::Hand, Card::WhiteKnight, 1),
            ]),
        Scenario::new("Gold Myr and another creature make two mana with the Drum")
            .interaction(&[Card::GoldMyr, Card::WhiteKnight])
            .battlefield(P0, &[Card::SpringleafDrum, Card::GoldMyr, Prop::Vanilla])
            .hand(P0, &[Card::WhiteKnight])
            .actions(&[
                ME.casts(Card::WhiteKnight),
                ME.tapped(Card::GoldMyr, 1),
                ME.tapped(Prop::Vanilla, 1),
                ME.tapped(Card::SpringleafDrum, 1),
                Resolve,
                ME.controls(Card::WhiteKnight, 1),
            ]),
        Scenario::new("The Drum and a creature tap for mana")
            .battlefield(P0, &[Card::SpringleafDrum, Prop::Vanilla])
            .actions(&[
                ME.activates(Card::SpringleafDrum, 0),
                ME.chooses_color(Colors::BLUE),
                ME.tapped(Card::SpringleafDrum, 1),
                ME.tapped(Prop::Vanilla, 1),
            ]),
        // CR 302.6 restricts a creature's own abilities with {T} in their cost;
        // the Drum's cost can tap a creature that just entered.
        Scenario::new("The Drum taps a creature that entered this turn")
            .interaction(&[Card::MotherOfRunes])
            .battlefield(P0, &[Card::Island, Card::Island, Card::SpringleafDrum])
            .hand(P0, &[Prop::Vanilla, Card::MotherOfRunes])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.casts(Card::MotherOfRunes),
                ME.tapped(Card::SpringleafDrum, 1),
                ME.tapped(Prop::Vanilla, 1),
                Resolve,
                ME.controls(Card::MotherOfRunes, 1),
            ]),
    ];
}
