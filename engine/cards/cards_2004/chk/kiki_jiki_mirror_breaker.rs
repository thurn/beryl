// Generated from the card store by `just card header`: notes go below the end marker.
//! Kiki-Jiki, Mirror Breaker {2}{R}{R}{R}
//! Legendary Creature — Goblin Shaman, 2/2
//!
//! Haste
//! {T}: Create a token that's a copy of target nonlegendary creature you control, except it has
//! haste. Sacrifice it at the beginning of the next end step.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KikiJikiMirrorBreaker
    .keywords(Keywords::HASTE)
    .excepts(&[CopyException(&[CopyChange::AddKeywords(Keywords::HASTE)])])
    .abilities(&[
        Ability::activated(Cost::TAP)
            .target(&TargetSpec::permanent(Filter::All(&[
                creature(),
                Filter::Not(&Filter::Supertypes(Supertypes::LEGENDARY)),
                Filter::Whose(&Players::You),
            ])))
            .effect(&sequence(&[
                create_copy_except(you(), target(), ExceptIx::new(0)),
                delay_with(1, those()),
            ])),
        Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
            .effect(&sacrifice(carried_objects_you_control())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const KIKI: &str = Card::KikiJikiMirrorBreaker;
    const CREATURE: &str = Prop::Vanilla;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Kiki-Jiki's doubled copies can attack and are both sacrificed")
                .interaction(&[Card::DoublingSeason])
                .permanents(
                    P0,
                    &[
                        Permanent::new(KIKI).sick(),
                        Permanent::new(CREATURE).tapped(),
                        Permanent::new(Prop::GreenCreature).tapped(),
                        Permanent::new(Card::DoublingSeason),
                    ],
                )
                .actions(&[
                    ME.activates(KIKI, 0),
                    ME.targets(CREATURE),
                    Resolve,
                    ME.controls(CREATURE, 3),
                    advance_to(1, TurnStep::BeginningOfCombat),
                    ME.passes(),
                    ME.attacks_with(CREATURE),
                    ME.attacks_with(CREATURE),
                    advance_to(1, TurnStep::DeclareAttackers),
                    ME.attacking(CREATURE, 2),
                    advance_to(1, TurnStep::End),
                    Resolve,
                    ME.controls(CREATURE, 1),
                ]),
        ];
}
