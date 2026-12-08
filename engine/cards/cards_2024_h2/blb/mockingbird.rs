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
    const STAFF: &str = Card::StaffOfTheStoryteller;
    const SPIRIT: &str = "Spirit Token";
    const MILLER: &str = Card::StitchersSupplier;
    const IMAGE: &str = Card::PhantasmalImage;
    const WINDS: &str = Card::WindsOfAbandon;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Mockingbird copies Orcish Bowmasters as a flying Bird and amasses")
            .interaction(&[Card::OrcishBowmasters])
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island; 2])
            .battlefield(P1, &[Card::OrcishBowmasters])
            .actions(&[
                ME.casts(MOCKINGBIRD),
                ME.x(1),
                Resolve,
                ME.picks_up_to(Card::OrcishBowmasters),
                ME.has_subtype(Card::OrcishBowmasters, Subtype::Bird, true),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.controls("Orc Army Token", 1),
            ]),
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
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .hand(P1, &[ENDLESS])
            .battlefield(P1, &[Card::Island; 2])
            .library(P0, &[Card::Island; 2])
            .actions(&[
                THEM.casts(ENDLESS),
                THEM.x(2),
                Resolve,
                THEM.pt(ENDLESS, 2, 2),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(ENDLESS),
                ME.controls(ENDLESS, 0),
                ME.has(Zone::Graveyard, MOCKINGBIRD, 1),
                THEM.pt(ENDLESS, 2, 2),
            ]),
        Scenario::new("Mockingbird copies the characteristics of a creature token")
            .interaction(&[STAFF])
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[MOCKINGBIRD])
            .battlefield(P0, &[Card::Island])
            .hand(P1, &[STAFF])
            .battlefield(P1, &[Card::Plains; 2])
            .library(P0, &[Card::Island; 2])
            .actions(&[
                THEM.casts(STAFF),
                Resolve,
                Resolve,
                Resolve,
                THEM.controls(SPIRIT, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(MOCKINGBIRD),
                Resolve,
                ME.picks_up_to(SPIRIT),
                ME.pt(SPIRIT, 1, 1),
                ME.has_subtype(SPIRIT, Subtype::Bird, true),
                ME.has_subtype(SPIRIT, Subtype::Spirit, true),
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
