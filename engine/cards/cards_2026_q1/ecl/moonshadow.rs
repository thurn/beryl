// Generated from the card store by `just card header`: notes go below the end marker.
//! Moonshadow {B}
//! Creature — Elemental, 7/7
//!
//! Menace
//! This creature enters with six -1/-1 counters on it.
//! Whenever one or more permanent cards are put into your graveyard from anywhere while this
//! creature has a -1/-1 counter on it, remove a -1/-1 counter from this creature.
// End of the generated card header.

use crate::prelude::*;

const PERMANENT_CARDS_IN_GRAVEYARD: Trigger = Trigger::of(
    TriggerEvent::PutIntoGraveyard { from: None },
    vellum_card::Subject::A(Filter::Types(Types::PERMANENT)),
)
.whose(Players::You)
.batched();

pub static CARD: CardDef = Printed::Moonshadow
    .keywords(Keywords::MENACE)
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::MinusOne,
            &Amount::Fixed(6),
        )),
        Ability::triggered(&PERMANENT_CARDS_IN_GRAVEYARD)
            .triggers_while(&Condition::Compare(
                Amount::Counters(this(), CounterKind::MinusOne),
                Comparison::AtLeast,
                Amount::Fixed(1),
            ))
            .effect(&remove_counters(this(), CounterKind::MinusOne, 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOONSHADOW: &str = Card::Moonshadow;
    const MILLER: &str = Card::StitchersSupplier;
    const BOLT: &str = Card::LightningBolt;
    const RITES: &str = Card::VillageRites;
    const STAFF: &str = Card::StaffOfTheStoryteller;
    const SPIRIT: &str = "Spirit Token";
    const HEXMAGE: &str = Card::VampireHexmage;

    const TWO_SWAMPS: &[Permanent] = &[
        Permanent::new(MOONSHADOW).counters(CounterKind::MinusOne, 6),
        Permanent::new(Card::Swamp),
        Permanent::new(Card::Swamp),
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Moonshadow enters as a 1/1 with six -1/-1 counters")
            .hand(P0, &[MOONSHADOW])
            .battlefield(P0, &[Card::Swamp])
            .actions(&[
                ME.casts(MOONSHADOW),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 6),
                ME.pt(MOONSHADOW, 1, 1),
            ]),
        Scenario::new("Milling three permanent cards triggers Moonshadow once")
            .permanents(P0, TWO_SWAMPS)
            .interaction(&[MILLER])
            .hand(P0, &[MILLER])
            .library(
                P0,
                &[Card::Forest, Card::Island, Prop::Vanilla, Card::Swamp],
            )
            .actions(&[
                ME.casts(MILLER),
                Resolve,
                Resolve,
                ME.has_cards(Zone::Graveyard, 3),
                stack(1),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 5),
                ME.pt(MOONSHADOW, 2, 2),
                stack(0),
            ]),
        Scenario::new("Milling only instants and sorceries does not trigger Moonshadow")
            .permanents(P0, TWO_SWAMPS)
            .interaction(&[MILLER, BOLT, Card::Ponder])
            .hand(P0, &[MILLER])
            .library(P0, &[BOLT, Card::Ponder, BOLT, Card::Swamp])
            .actions(&[
                ME.casts(MILLER),
                Resolve,
                Resolve,
                ME.has_cards(Zone::Graveyard, 3),
                stack(0),
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 6),
            ]),
        Scenario::new("A creature card dying triggers Moonshadow and a token does not")
            .interaction(&[STAFF, RITES])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                ],
            )
            .permanents(
                P0,
                &[Permanent::new(MOONSHADOW).counters(CounterKind::MinusOne, 6)],
            )
            .hand(P0, &[STAFF, RITES, RITES])
            .library(P0, &[Card::Swamp; 5])
            .actions(&[
                ME.casts(STAFF),
                Resolve,
                Resolve,
                Resolve,
                ME.controls(SPIRIT, 1),
                ME.casts(RITES),
                ME.picks(SPIRIT),
                ME.controls(SPIRIT, 0),
                stack(1),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 6),
                ME.casts(RITES),
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                stack(2),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 5),
                Resolve,
            ]),
        Scenario::new("Moonshadow stops triggering after its last counter is removed")
            .permanents(P0, TWO_SWAMPS)
            .battlefield(P0, &[HEXMAGE])
            .interaction(&[MILLER, HEXMAGE])
            .hand(P0, &[MILLER])
            .library(P0, &[Card::Forest; 4])
            .actions(&[
                ME.activates(HEXMAGE, 0),
                ME.targets(MOONSHADOW),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 5),
                Resolve,
                ME.counters(MOONSHADOW, CounterKind::MinusOne, 0),
                ME.pt(MOONSHADOW, 7, 7),
                ME.casts(MILLER),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Card::Forest, 3),
                stack(0),
            ]),
    ];
}
