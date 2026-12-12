// Generated from the card store by `just card header`: notes go below the end marker.
//! Emperor of Bones {1}{B}
//! Creature — Skeleton Noble, 2/2
//!
//! At the beginning of combat on your turn, exile up to one target card from a graveyard.
//! {1}{B}: Adapt 2.
//! Whenever one or more +1/+1 counters are put on this creature, put a creature card exiled with
//! this creature onto the battlefield under your control with a finality counter on it. It gains
//! haste. Sacrifice it at the beginning of the next end step.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::Subject;

/// The creature card comes only from the cards exiled with this object, so a new object
/// after it left and returned has none ([CR 406.6]: cards exiled by an ability are linked
/// to the object that exiled them). Finality counters are not an ability, so the creature
/// is still exiled if it loses all abilities ([CR 122.1h]).
///
/// [CR 406.6]: https://yawgatog.com/resources/magic-rules/#R4066
/// [CR 122.1h]: https://yawgatog.com/resources/magic-rules/#R1221h
pub static CARD: CardDef = Printed::EmperorOfBones
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::BeginningOfCombat, Players::You))
            .target(&TargetSpec::up_to_one(
                TargetKind::GraveyardCard,
                Filter::Any,
            ))
            .effect(&exile_linked(target())),
        Ability::activated(Cost::mana(mana("{1}{B}"))).effect(&Effect::Adapt(2)),
        Ability::triggered(
            &Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This).batched(),
        )
        .effect(&sequence(&[
            choose(
                you(),
                matching(&exiled_with_this(), Filter::Types(Types::CREATURE)),
                Prompt::new(Purpose::Look)
                    .most(1)
                    .places(Place::Battlefield, Place::None),
            ),
            put_onto_battlefield(&PutOnto {
                objects: those(),
                under: Some(Players::You),
                tapped: false,
                linked: false,
                attacking: None,
                counters: Some((CounterKind::Finality, 1)),
            }),
            modify(
                those(),
                &[Modification::AddKeywords(Keywords::HASTE)],
                Duration::Indefinite,
            ),
            delay_with(3, those()),
        ])),
        Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
            .effect(&sacrifice(carried_objects_you_control())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EMPEROR: &str = Card::EmperorOfBones;
    const CREATURE: &str = Prop::GreenCreature;
    const SWAMPS: &[&str] = &[Card::Swamp; 4];

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(1, P0, TurnStep::PrecombatMain)
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The creature returns under its exiler's control with a finality counter and haste,
        // attacks, and at the beginning of the end step is sacrificed: the finality counter
        // exiles it instead of putting it into the graveyard.
        setup("Adapting puts the exiled creature onto the battlefield with haste and finality")
            .battlefield(P0, &[EMPEROR, Card::Swamp, Card::Swamp])
            .graveyard(P1, &[CREATURE])
            .actions(&[
                ME.passes(),
                ME.target_count(1),
                Resolve,
                THEM.has(Zone::Exile, CREATURE, 1),
                ME.activates(EMPEROR, 1),
                Resolve,
                ME.counters(EMPEROR, CounterKind::PlusOne, 2),
                Resolve,
                ME.controls(CREATURE, 1),
                ME.passes(),
                ME.attacks_with(CREATURE),
                ME.done_attacking(),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(CREATURE, 0),
                THEM.has(Zone::Exile, CREATURE, 1),
                THEM.has(Zone::Graveyard, CREATURE, 0),
            ]),
        // Adapt does nothing with a +1/+1 counter on the creature, so nothing triggers.
        setup("Adapting with a +1/+1 counter already on it does nothing")
            .battlefield(P0, SWAMPS)
            .permanents(
                P0,
                &[Permanent::new(EMPEROR).counters(CounterKind::PlusOne, 1)],
            )
            .graveyard(P1, &[CREATURE])
            .actions(&[
                ME.passes(),
                ME.target_count(1),
                Resolve,
                ME.activates(EMPEROR, 1),
                Resolve,
                ME.counters(EMPEROR, CounterKind::PlusOne, 1),
                stack(0),
                ME.controls(CREATURE, 0),
            ]),
        // Only a creature card can be put onto the battlefield.
        setup("A noncreature card exiled with it cannot be put onto the battlefield")
            .battlefield(P0, &[EMPEROR, Card::Swamp, Card::Swamp])
            .graveyard(P1, &[Prop::Instant])
            .actions(&[
                ME.passes(),
                ME.target_count(1),
                Resolve,
                ME.activates(EMPEROR, 1),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, Prop::Instant, 1),
                ME.has(Zone::Battlefield, Prop::Instant, 0),
                stack(0),
            ]),
        // The trigger is "up to one", so choosing no target exiles nothing.
        setup("Adapting with nothing exiled with it puts nothing onto the battlefield")
            .battlefield(P0, &[EMPEROR, Card::Swamp, Card::Swamp])
            .graveyard(P1, &[CREATURE])
            .actions(&[
                ME.passes(),
                ME.target_count(0),
                Resolve,
                ME.activates(EMPEROR, 1),
                Resolve,
                ME.counters(EMPEROR, CounterKind::PlusOne, 2),
                Resolve,
                THEM.has(Zone::Graveyard, CREATURE, 1),
                ME.controls(CREATURE, 0),
                stack(0),
            ]),
        // A creature card exiled with the old Emperor is not linked to the new object.
        setup("Emperor leaving and returning loses the cards exiled with it")
            .interaction(&[Card::Unsubstantiate])
            .battlefield(
                P0,
                &[EMPEROR, Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp],
            )
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Card::Unsubstantiate])
            .graveyard(P1, &[CREATURE])
            .actions(&[
                ME.passes(),
                THEM.passes(),
                ME.target_count(1),
                Resolve,
                ME.passes(),
                THEM.casts(Card::Unsubstantiate),
                Resolve,
                ME.has(Zone::Hand, EMPEROR, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts(EMPEROR),
                Resolve,
                ME.activates(EMPEROR, 1),
                Resolve,
                ME.counters(EMPEROR, CounterKind::PlusOne, 2),
                Resolve,
                THEM.has(Zone::Exile, CREATURE, 1),
                ME.controls(CREATURE, 0),
            ]),
    ];
}
