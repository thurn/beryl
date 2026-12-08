// Generated from the card store by `just card header`: notes go below the end marker.
//! Mockingbird {X}{U}
//! Creature — Bird Bard, 1/1
//!
//! Flying
//! You may have this creature enter as a copy of any creature on the battlefield with mana value
//! less than or equal to the amount of mana spent to cast this creature, except it's a Bird in
//! addition to its other types and it has flying.
// End of the generated card header.

use crate::prelude::*;

static SPENT_ON_THIS: Amount = Amount::ManaSpent(Objects::This);
static COPYABLE: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::ManaValueAtMostOf(&SPENT_ON_THIS),
]);

pub static CARD: CardDef = Printed::Mockingbird
    .keywords(Keywords::FLYING)
    .abilities(&[Ability::replacing(&Replacement::enter_as_copy(
        &COPYABLE,
        Some(ExceptIx::new(0)),
    ))])
    .excepts(&[CopyException(&[
        CopyChange::AddSubtype(Subtype::Bird),
        CopyChange::AddKeywords(Keywords::FLYING),
    ])])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MOCKINGBIRD: &str = Card::Mockingbird;
    const MOTHER: &str = Card::MotherOfRunes;
    const ENDLESS: &str = Card::EndlessOne;
    const MARIT_LAGE: &str = "Marit Lage";
    const MILLER: &str = Card::DarkMatterManipulator;
    const IMAGE: &str = Card::PhantasmalImage;
    const WINDS: &str = Card::WindsOfAbandon;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mockingbird copies a one-mana creature for X = 0")
            .interaction(&[MOTHER])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .permanents(
                P1,
                &[Permanent::new(MOTHER)
                    .tapped()
                    .counters(CounterKind::PlusOne, 2)],
            )
            .actions(&[
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(MOTHER),
                ME.pt(MOTHER, 1, 1),
                ME.tapped(MOTHER, 0),
                ME.counters(MOTHER, CounterKind::PlusOne, 0),
                ME.has_subtype(MOTHER, Subtype::Bird, true),
                ME.has_subtype(MOTHER, Subtype::Human, true),
            ]),
        Scenario::new("Mockingbird counts the extra mana paid for Trinisphere")
            .interaction(&[Card::Trinisphere])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island; 3])
            .battlefield(P1, &[Card::Trinisphere, Prop::Vanilla])
            .actions(&[
                ME.casts(MOCKINGBIRD),
                ME.x(0),
                ME.tapped(Card::Island, 3),
                Resolve,
                ME.picks_up_to(Prop::Vanilla),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
        Scenario::new("Mockingbird can decline an available copy")
            .interaction(&[MOTHER])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[MOTHER])
            .actions(&[
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.done_picking(),
                ME.pt(MOCKINGBIRD, 1, 1),
                ME.has_subtype(MOCKINGBIRD, Subtype::Bird, true),
                ME.has_subtype(MOCKINGBIRD, Subtype::Bard, true),
            ]),
        Scenario::new("Mockingbird enters as Endless One with X equal to zero")
            .interaction(&[ENDLESS])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .permanents(
                P1,
                &[Permanent::new(ENDLESS).counters(CounterKind::PlusOne, 2)],
            )
            .actions(&[
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(ENDLESS),
                ME.controls(ENDLESS, 0),
                ME.has(Zone::Graveyard, MOCKINGBIRD, 1),
                THEM.pt(ENDLESS, 2, 2),
            ]),
        Scenario::new("Mockingbird copies the characteristics of a creature token")
            .interaction(&[Card::DarkDepths])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .permanents(
                P1,
                &[Permanent::new(Card::DarkDepths).counters(CounterKind::Ice, 0)],
            )
            .actions(&[
                Resolve,
                THEM.controls(MARIT_LAGE, 1),
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(MARIT_LAGE),
                ME.pt(MARIT_LAGE, 20, 20),
                ME.has_subtype(MARIT_LAGE, Subtype::Bird, true),
                ME.has_subtype(MARIT_LAGE, Subtype::Avatar, true),
            ]),
        Scenario::new("Mockingbird inherits the copiable values of another copy")
            .interaction(&[MOTHER, IMAGE, WINDS])
            .hand(P0, &[IMAGE, WINDS, MOCKINGBIRD])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .battlefield(P1, &[MOTHER])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(IMAGE),
                Resolve,
                ME.picks_up_to(MOTHER),
                ME.casts(WINDS),
                Resolve,
                THEM.picks_up_to(Card::Island),
                THEM.has(Zone::Exile, MOTHER, 1),
                ME.casts(MOCKINGBIRD),
                ME.x(0),
                Resolve,
                ME.picks_up_to(MOTHER),
                ME.controls(MOTHER, 2),
            ]),
        Scenario::new("Mockingbird triggers the copied creature's enters ability")
            .interaction(&[MILLER])
            .hand(P0, &[MOCKINGBIRD])
            .library(P0, &[Card::Forest; 4])
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[MILLER])
            .actions(&[
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(MILLER),
                stack(1),
                Resolve,
                ME.has(Zone::Graveyard, Card::Forest, 3),
            ]),
    ];
}
