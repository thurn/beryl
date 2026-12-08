// Generated from the card store by `just card header`: notes go below the end marker.
//! Wastescape Battlemage {1}{C}
//! Creature — Eldrazi Wizard, 2/2
//!
//! Kicker {G} and/or {1}{U}
//! When you cast this spell, if it was kicked with its {G} kicker, exile target artifact or
//! enchantment an opponent controls.
//! When you cast this spell, if it was kicked with its {1}{U} kicker, return target creature an
//! opponent controls to its owner's hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WastescapeBattlemage
    .abilities(&[
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .only_if(&Condition::Paid(CastingKind::Kicker))
            .target(&TargetSpec::permanent(Filter::All(&[
                Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT)),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&exile(target())),
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .only_if(&Condition::Paid(CastingKind::SecondKicker))
            .target(&TargetSpec::permanent(Filter::All(&[
                creature(),
                Filter::Whose(&Players::EachOpponent),
            ])))
            .effect(&return_to_hand(target())),
    ])
    .casting(&[
        CastingOption::Kicker {
            cost: mana("{G}"),
            min_x: 0,
        },
        CastingOption::Kicker {
            cost: mana("{1}{U}"),
            min_x: 0,
        },
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::WastescapeBattlemage;

    const fn cast(costs: Castings) -> Action {
        Action::Cast {
            player: P0,
            card: SPELL,
            face: FaceIx::FRONT,
            costs,
        }
    }

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .interaction(&[Card::StripMine])
            .hand(P0, &[SPELL])
            .battlefield(P1, &[Prop::Artifact, Prop::GreenCreature])
    }

    const BOTH: Castings = Castings::only(0).with(1);
    const BOTH_ACTIONS: &[Action] = &[
        cast(BOTH),
        Action::order_trigger(P0, SPELL, 1),
        stack(3),
        Resolve,
        Resolve,
        THEM.has(Zone::Hand, Prop::GreenCreature, 1),
        THEM.has(Zone::Exile, Prop::Artifact, 1),
        Resolve,
        ME.controls(SPELL, 1),
    ];

    pub const SCENARIOS: &[Scenario] = &[
        setup("An unkicked Battlemage has no cast triggers")
            .battlefield(P0, &[Card::StripMine; 2])
            .actions(&[ME.casts(SPELL), stack(1), Resolve, ME.controls(SPELL, 1)]),
        setup("The green kicker exiles only the artifact")
            .battlefield(P0, &[Card::StripMine, Card::StripMine, Card::Forest])
            .actions(&[
                cast(Castings::only(0)),
                stack(2),
                Resolve,
                THEM.has(Zone::Exile, Prop::Artifact, 1),
                THEM.controls(Prop::GreenCreature, 1),
            ]),
        setup("The blue kicker returns only the creature")
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::Island,
                ],
            )
            .actions(&[
                cast(Castings::only(1)),
                stack(2),
                Resolve,
                THEM.has(Zone::Hand, Prop::GreenCreature, 1),
                THEM.controls(Prop::Artifact, 1),
            ]),
        setup("Both Battlemage kickers put independent triggers on the stack")
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::Forest,
                    Card::Island,
                ],
            )
            .actions(BOTH_ACTIONS),
        setup("Eye of Ugin reduces the double-kicked Battlemage to colorless, green, and blue")
            .interaction(&[Card::EyeOfUgin, Card::StripMine])
            .battlefield(
                P0,
                &[Card::EyeOfUgin, Card::StripMine, Card::Forest, Card::Island],
            )
            .actions(BOTH_ACTIONS),
    ];
}
