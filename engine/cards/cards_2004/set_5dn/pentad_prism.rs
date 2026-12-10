// Generated from the card store by `just card header`: notes go below the end marker.
//! Pentad Prism {2}
//! Artifact
//!
//! Sunburst (This artifact enters with a charge counter on it for each color of mana spent to cast
//! it.)
//! Remove a charge counter from this artifact: Add one mana of any color.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PentadPrism
    .abilities(&[
        Ability::sunburst(),
        Ability::mana(
            Cost::part(&CostPart::remove(CounterKind::Charge)),
            ManaSet::any_color(1),
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PRISM: &str = Card::PentadPrism;

    const TWO: &[Permanent] = &[Permanent::new(PRISM).counters(CounterKind::Charge, 2)];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Pentad Prism cast with two colors enters with two charge counters")
            .hand(P0, &[PRISM])
            .battlefield(P0, &[Card::Island, Card::Mountain])
            .actions(&[
                ME.casts(PRISM),
                Resolve,
                ME.counters(PRISM, CounterKind::Charge, 2),
            ]),
        Scenario::new("Pentad Prism cast with one color enters with one charge counter")
            .hand(P0, &[PRISM])
            .battlefield(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(PRISM),
                Resolve,
                ME.counters(PRISM, CounterKind::Charge, 1),
            ]),
        Scenario::new("Pentad Prism cast with colorless mana only enters with no counters")
            .hand(P0, &[PRISM])
            .battlefield(P0, &[Card::Wastes, Card::Wastes])
            .actions(&[
                ME.casts(PRISM),
                Resolve,
                ME.counters(PRISM, CounterKind::Charge, 0),
                ME.controls(PRISM, 1),
            ]),
        // The Plains leaves two of the flier's {1}{W}{W} to the Prism, which spends a counter
        // for each and stays on the battlefield at no counters.
        Scenario::new("Pentad Prism pays for a spell with its counters and stays at none")
            .permanents(P0, TWO)
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Flier])
            .actions(&[
                ME.casts(Prop::Flier),
                ME.counters(PRISM, CounterKind::Charge, 0),
                Resolve,
                ME.controls(Prop::Flier, 1),
                ME.controls(PRISM, 1),
            ]),
    ];
}
