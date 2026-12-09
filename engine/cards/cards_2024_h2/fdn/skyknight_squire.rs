// Generated from the card store by `just card header`: notes go below the end marker.
//! Skyknight Squire {1}{W}
//! Creature — Cat Scout, 1/1
//!
//! Whenever another creature you control enters, put a +1/+1 counter on this creature.
//! As long as this creature has three or more +1/+1 counters on it, it has flying and is a Knight
//! in addition to its other types.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SkyknightSquire
    .abilities(&[
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::Another(creature_you_control()),
        ))
        .effect(&add_counters(this(), CounterKind::PlusOne, 1)),
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Compare(
                Amount::Counters(this(), CounterKind::PlusOne),
                Comparison::AtLeast,
                Amount::Fixed(3),
            )),
            modifications: &[
                Modification::AddKeywords(Keywords::FLYING),
                Modification::AddSubtype(Subtype::Knight),
            ],
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SQUIRE: &str = Card::SkyknightSquire;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The third counter gives the Squire flying and the Knight type")
            .permanents(
                P0,
                &[Permanent::new(SQUIRE).counters(CounterKind::PlusOne, 2)],
            )
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Card::SavannahLions])
            .actions(&[
                ME.has_subtype(SQUIRE, Subtype::Knight, false),
                ME.casts(Card::SavannahLions),
                Resolve,
                Resolve,
                ME.counters(SQUIRE, CounterKind::PlusOne, 3),
                ME.has_subtype(SQUIRE, Subtype::Knight, true),
                ME.pt(SQUIRE, 4, 4),
                ME.has_subtype(Card::SavannahLions, Subtype::Knight, false),
            ]),
        Scenario::new("The Squire's own entering gives it no counter")
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .hand(P0, &[SQUIRE])
            .actions(&[
                ME.casts(SQUIRE),
                Resolve,
                ME.counters(SQUIRE, CounterKind::PlusOne, 0),
            ]),
    ];
}
