// Generated from the card store by `just card header`: notes go below the end marker.
//! Venerated Loxodon {4}{W}
//! Creature — Elephant Cleric, 4/4
//!
//! Convoke (Your creatures can help cast this spell. Each creature you tap while casting this spell
//! pays for {1} or one mana of that creature's color.)
//! When this creature enters, put a +1/+1 counter on each creature that convoked it.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::VeneratedLoxodon
    .keywords(Keywords::CONVOKE)
    .abilities(&[when_enters(&add_counters(
        Objects::Convoked,
        CounterKind::PlusOne,
        1,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.51a permits a multicolored creature to pay one mana of
        // any of its colors. Watchwolf pays the white symbol, not the generic mana.
        Scenario::new("a green and white creature convokes white mana")
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::GreenWhiteCreature,
                ],
            )
            .hand(P0, &[Card::VeneratedLoxodon])
            .actions(&[
                ME.casts(Card::VeneratedLoxodon),
                ME.tapped(Prop::GreenWhiteCreature, 1),
                ME.tapped(Card::Island, 4),
                Resolve,
                Resolve,
                ME.counters(Prop::GreenWhiteCreature, CounterKind::PlusOne, 1),
            ]),
        // CR 400.7 makes the returning Loxodon a new object. It was not cast,
        // so its enters ability has no creatures that convoked it to put counters on.
        Scenario::new("Flickerwisp returns Loxodon without convoking it")
            .interaction(&[Card::Flickerwisp])
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(
                P0,
                &[
                    Card::VeneratedLoxodon,
                    Prop::GreenCreature,
                    Prop::GreenWhiteCreature,
                    Prop::ColorlessCreature,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .hand(P0, &[Card::Flickerwisp])
            .actions(&[
                ME.casts(Card::Flickerwisp),
                Resolve,
                ME.targets(Card::VeneratedLoxodon),
                Resolve,
                ME.has(Zone::Exile, Card::VeneratedLoxodon, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                Resolve,
                ME.controls(Card::VeneratedLoxodon, 1),
                ME.counters(Prop::GreenCreature, CounterKind::PlusOne, 0),
                ME.counters(Prop::GreenWhiteCreature, CounterKind::PlusOne, 0),
                ME.counters(Prop::ColorlessCreature, CounterKind::PlusOne, 0),
            ]),
    ];
}
