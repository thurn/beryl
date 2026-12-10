// Generated from the card store by `just card header`: notes go below the end marker.
//! Arcbound Ravager {2}
//! Artifact Creature — Beast, 0/0
//!
//! Sacrifice an artifact: Put a +1/+1 counter on this creature.
//! Modular 1 (This creature enters with a +1/+1 counter on it. When it dies, you may put its +1/+1
//! counters on target artifact creature.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ArcboundRavager
    .abilities(&[
        Ability::activated(Cost::part(&CostPart::sacrifice(Filter::Types(
            Types::ARTIFACT,
        ))))
        .effect(&add_counters(this(), CounterKind::PlusOne, 1)),
        Ability::modular(1),
        Ability::modular_dies(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.43a moves every +1/+1 counter the creature had when it died, including the ones
        // its own ability added in response to removal.
        Scenario::new("Modular moves three counters after two artifacts are sacrificed")
            .interaction(&[Card::Damn, Card::MyrRetriever])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::MyrRetriever])
            .permanents(
                P0,
                &[
                    Permanent::new(Card::ArcboundRavager).counters(CounterKind::PlusOne, 1),
                    Permanent::new(Prop::Artifact),
                    Permanent::new(Prop::Artifact),
                ],
            )
            .hand(P0, &[Card::Damn])
            .actions(&[
                ME.casts(Card::Damn),
                ME.targets(Card::ArcboundRavager),
                ME.activates(Card::ArcboundRavager, 0),
                ME.picks(Prop::Artifact),
                Resolve,
                ME.activates(Card::ArcboundRavager, 0),
                ME.picks(Prop::Artifact),
                Resolve,
                ME.counters(Card::ArcboundRavager, CounterKind::PlusOne, 3),
                ME.controls(Prop::Artifact, 0),
                Resolve,
                ME.has(Zone::Graveyard, Card::ArcboundRavager, 1),
                Resolve,
                ME.yes(),
                ME.counters(Card::MyrRetriever, CounterKind::PlusOne, 3),
            ]),
        Scenario::new("Arcbound Ravager sacrifices itself and modular still triggers")
            .interaction(&[Card::MyrRetriever])
            .battlefield(P0, &[Card::MyrRetriever])
            .permanents(
                P0,
                &[Permanent::new(Card::ArcboundRavager).counters(CounterKind::PlusOne, 1)],
            )
            .actions(&[
                ME.activates(Card::ArcboundRavager, 0),
                ME.picks(Card::ArcboundRavager),
                ME.has(Zone::Graveyard, Card::ArcboundRavager, 1),
                Resolve,
                ME.yes(),
                Resolve,
                ME.counters(Card::MyrRetriever, CounterKind::PlusOne, 1),
            ]),
        // CR 603.3d removes a triggered ability with no legal target from the stack.
        Scenario::new("Modular has no target without another artifact creature")
            .permanents(
                P0,
                &[Permanent::new(Card::ArcboundRavager).counters(CounterKind::PlusOne, 1)],
            )
            .actions(&[
                ME.activates(Card::ArcboundRavager, 0),
                Resolve,
                ME.has(Zone::Graveyard, Card::ArcboundRavager, 1),
                stack(0),
            ]),
        // CR 702.43a modular triggers when the creature is put into a graveyard, not when it
        // leaves the battlefield some other way.
        Scenario::new("Modular does not trigger when the creature returns to hand")
            .interaction(&[Card::MyrRetriever])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Prop::Removal])
            .battlefield(P1, &[Card::MyrRetriever])
            .permanents(
                P1,
                &[Permanent::new(Card::ArcboundRavager).counters(CounterKind::PlusOne, 1)],
            )
            .actions(&[
                ME.casts(Prop::Removal),
                ME.targets(Card::ArcboundRavager),
                Resolve,
                THEM.has(Zone::Hand, Card::ArcboundRavager, 1),
                stack(0),
                THEM.counters(Card::MyrRetriever, CounterKind::PlusOne, 0),
            ]),
    ];
}
