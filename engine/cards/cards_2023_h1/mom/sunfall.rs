// Generated from the card store by `just card header`: notes go below the end marker.
//! Sunfall {3}{W}{W}
//! Sorcery
//!
//! Exile all creatures. Incubate X, where X is the number of creatures exiled this way. (Create an
//! Incubator token with X +1/+1 counters on it and "{2}: Transform this token." It transforms into
//! a 0/0 Phyrexian artifact creature.)
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{INCUBATOR, incubate};

pub static CARD: CardDef = Printed::Sunfall
    .abilities(&[Ability::spell().effect(&sequence(&[
        exile(permanents(Filter::Types(Types::CREATURE))),
        Effect::Keyword(&incubate(Amount::ThatMany)),
    ]))])
    .card()
    .creating(&[&INCUBATOR]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::INCUBATOR_TOKEN;

    /// The name of the Incubator's back face.
    const PHYREXIAN_TOKEN: &str = "Phyrexian Token";

    const SUNFALL: &str = Card::Sunfall;

    pub const SCENARIOS: &[Scenario] = &[
        // Every creature on both sides is exiled, and the Incubator gets one counter for each.
        // For {2} it transforms into a 0/0 Phyrexian that the four counters make a 4/4.
        Scenario::new("Sunfall incubates for each creature exiled and the Incubator becomes a 4/4")
            .hand(P0, &[SUNFALL])
            .battlefield(P0, &[Card::Plains; 7])
            .permanents(
                P0,
                &[
                    Permanent::new(Prop::Vanilla).sick(),
                    Permanent::new(Prop::Flier).sick(),
                ],
            )
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .actions(&[
                ME.casts(SUNFALL),
                Resolve,
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.controls(Prop::Vanilla, 0),
                THEM.controls(Prop::Flier, 0),
                ME.counters(INCUBATOR_TOKEN, CounterKind::PlusOne, 4),
                ME.activates(INCUBATOR_TOKEN, 0),
                Resolve,
                ME.counters(PHYREXIAN_TOKEN, CounterKind::PlusOne, 4),
                ME.token_pt(PHYREXIAN_TOKEN, 4, 4),
            ]),
        // With no creatures to exile Sunfall incubates 0: the Incubator is made with no counters.
        Scenario::new("Sunfall with no creatures makes an Incubator with no counters")
            .hand(P0, &[SUNFALL])
            .battlefield(P0, &[Card::Plains; 5])
            .actions(&[
                ME.casts(SUNFALL),
                Resolve,
                ME.counters(INCUBATOR_TOKEN, CounterKind::PlusOne, 0),
                ME.controls(INCUBATOR_TOKEN, 1),
            ]),
    ];
}
