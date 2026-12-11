// Generated from the card store by `just card header`: notes go below the end marker.
//! Sharktocrab {2}{G}{U}
//! Creature — Shark Octopus Crab, 4/4
//!
//! {2}{G}{U}: Adapt 1. (If this creature has no +1/+1 counters on it, put a +1/+1 counter on it.)
//! Whenever one or more +1/+1 counters are put on this creature, tap target creature an opponent
//! controls. That creature doesn't untap during its controller's next untap step.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::Subject;

pub static CARD: CardDef = Printed::Sharktocrab
    .abilities(&[
        Ability::activated(Cost::mana(mana("{2}{G}{U}"))).effect(&Effect::Adapt(1)),
        Ability::triggered(
            &Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This).batched(),
        )
        .target(&TargetSpec::one(
            TargetKind::Permanent,
            Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        ))
        .effect(&sequence(&[
            Effect::Tap(target()),
            skip_next_untap(target()),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHARK: &str = Card::Sharktocrab;
    const CREATURE: &str = Prop::GreenCreature;
    const LANDS: &[&str] = &[Card::Forest, Card::Forest, Card::Island, Card::Island];

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P1, &[CREATURE])
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Adapting taps the opponent's creature, which skips its next untap step")
            .battlefield(
                P0,
                &[
                    SHARK,
                    Card::Forest,
                    Card::Forest,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.activates(SHARK, 0),
                Resolve,
                ME.counters(SHARK, CounterKind::PlusOne, 1),
                Resolve,
                THEM.tapped(CREATURE, 1),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::Upkeep),
                THEM.tapped(CREATURE, 1),
            ]),
        // Adapt puts counters only on a creature with no +1/+1 counter, so nothing triggers.
        setup("Adapting with a +1/+1 counter already on it does nothing")
            .battlefield(P0, LANDS)
            .permanents(
                P0,
                &[Permanent::new(SHARK).counters(CounterKind::PlusOne, 1)],
            )
            .actions(&[
                ME.activates(SHARK, 0),
                Resolve,
                ME.counters(SHARK, CounterKind::PlusOne, 1),
                stack(0),
                THEM.tapped(CREATURE, 0),
            ]),
        // Kalonian Hydra's attack trigger puts two +1/+1 counters on Sharktocrab at once,
        // which triggers it once, not once per counter.
        setup("Two +1/+1 counters put at once by another effect trigger it once")
            .interaction(&[Card::KalonianHydra])
            .permanents(
                P0,
                &[
                    Permanent::new(SHARK).counters(CounterKind::PlusOne, 2),
                    Permanent::new(Card::KalonianHydra).counters(CounterKind::PlusOne, 4),
                ],
            )
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::KalonianHydra),
                ME.done_attacking(),
                Resolve,
                ME.counters(SHARK, CounterKind::PlusOne, 4),
                stack(1),
                Resolve,
                stack(0),
                THEM.tapped(CREATURE, 1),
            ]),
        // Only +1/+1 counters trigger it.
        setup("A -1/-1 counter put on it does not trigger it")
            .interaction(&[Card::Scar])
            .battlefield(P0, &[SHARK, Card::Swamp])
            .hand(P0, &[Card::Scar])
            .actions(&[
                ME.casts(Card::Scar),
                ME.targets(SHARK),
                Resolve,
                ME.counters(SHARK, CounterKind::MinusOne, 1),
                stack(0),
                THEM.tapped(CREATURE, 0),
            ]),
        // Bolster puts the counters on Sandsteppe Scavenger, the creature with the least
        // toughness, so only counters put on Sharktocrab itself trigger it.
        setup("+1/+1 counters put on another creature do not trigger it")
            .interaction(&[Card::SandsteppeScavenger])
            .battlefield(
                P0,
                &[
                    SHARK,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .hand(P0, &[Card::SandsteppeScavenger])
            .actions(&[
                ME.casts(Card::SandsteppeScavenger),
                Resolve,
                Resolve,
                ME.counters(Card::SandsteppeScavenger, CounterKind::PlusOne, 2),
                stack(0),
                THEM.tapped(CREATURE, 0),
            ]),
    ];
}
