// Generated from the card store by `just card header`: notes go below the end marker.
//! Sparring Regimen {2}{W}
//! Enchantment
//!
//! When this enchantment enters, learn. (You may reveal a Lesson card you own from outside the game
//! and put it into your hand, or discard a card to draw a card.)
//! Whenever you attack, put a +1/+1 counter on target attacking creature and untap it.
// End of the generated card header.

use crate::prelude::*;

static ATTACKING_CREATURE: TargetSpec = TargetSpec::permanent(Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Attacking,
]));

pub static CARD: CardDef = Printed::SparringRegimen
    .abilities(&[
        when_enters(&learn()),
        Ability::triggered(&Trigger::attack(Players::You))
            .target(&ATTACKING_CREATURE)
            .effect(&sequence(&[
                add_counters(target(), CounterKind::PlusOne, 1),
                Effect::Untap(target()),
            ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const REGIMEN: &str = Card::SparringRegimen;
    const LESSON: &str = Card::EarthbendingLesson;
    const BASE: Scenario = Scenario::setup()
        .battlefield(P0, &[Card::Plains, Card::Plains, Card::Plains])
        .hand(P0, &[REGIMEN]);

    pub const SCENARIOS: &[Scenario] = &[
        BASE.titled("Sparring Regimen: learn reveals a Lesson from the sideboard")
            .interaction(&[LESSON])
            .sideboard(P0, &[LESSON])
            .actions(&[
                ME.casts(REGIMEN),
                Resolve,
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.picks_up_to(LESSON),
                ME.has(Zone::Hand, LESSON, 1),
            ]),
        BASE.titled("Sparring Regimen: learn without a Lesson rummages")
            .hand(P0, &[REGIMEN, Prop::Vanilla, Card::Plains])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(REGIMEN),
                Resolve,
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.picks(Prop::Vanilla),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        BASE.titled("Sparring Regimen: the counter and untap go to the one target")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Prop::Vanilla,
                    Prop::Flier,
                ],
            )
            .actions(&[
                ME.casts(REGIMEN),
                Resolve,
                Resolve,
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.attacks_with(Prop::Flier),
                ME.targets(Prop::Flier),
                Resolve,
                ME.counters(Prop::Flier, CounterKind::PlusOne, 1),
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 0),
                ME.tapped(Prop::Flier, 0),
                ME.tapped(Prop::Vanilla, 1),
            ]),
    ];
}
