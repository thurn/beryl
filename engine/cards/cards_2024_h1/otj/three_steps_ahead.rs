// Generated from the card store by `just card header`: notes go below the end marker.
//! Three Steps Ahead {U}
//! Instant
//!
//! Spree (Choose one or more additional costs.)
//! + {1}{U} — Counter target spell.
//! + {3} — Create a token that's a copy of target artifact or creature you control.
//! + {2} — Draw two cards, then discard a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ThreeStepsAhead
    .abilities(&[Ability::modal(&Modal::spree(&[
        Mode::new(
            &counter(target()),
            &[TargetSpec::one(TargetKind::Spell, Filter::Any)],
        )
        .costed(mana("{1}{U}"), None),
        Mode::new(
            &create_copy(you(), target()),
            &[TargetSpec::permanent(Filter::All(&[
                Filter::AnyOf(&[Filter::Types(Types::ARTIFACT), creature()]),
                Filter::Whose(&you()),
            ]))],
        )
        .costed(mana("{3}"), None),
        Mode::new(&sequence(&[draw(you(), 2), discard(you(), 1)]), &[]).costed(mana("{2}"), None),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const STEPS: &str = Card::ThreeStepsAhead;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Three Steps Ahead draws two cards and discards one")
            .hand(P0, &[STEPS])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .battlefield(P0, &[Card::Island; 5])
            .actions(&[
                ME.casts(STEPS),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                ME.has(Zone::Graveyard, STEPS, 1),
            ]),
        Scenario::new("Three Steps Ahead copies an artifact or creature you control")
            .hand(P0, &[STEPS])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Vanilla,
                ],
            )
            .actions(&[
                ME.casts(STEPS),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::Mode, Pick::Pass),
                Resolve,
                ME.controls(Prop::Vanilla, 2),
            ]),
        Scenario::new("Three Steps Ahead with every mode counters, copies and loots")
            .hand(P0, &[STEPS, Prop::UntargetedSpell])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Vanilla,
                ],
            )
            .actions(&[
                ME.casts(Prop::UntargetedSpell),
                ME.casts(STEPS),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                Resolve,
                ME.controls(Prop::Vanilla, 2),
                ME.has(Zone::Graveyard, Prop::UntargetedSpell, 1),
                ME.has_cards(Zone::Hand, 1),
            ]),
        Scenario::new("Three Steps Ahead does nothing when its only target is countered")
            .hand(P0, &[STEPS, Prop::UntargetedSpell])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .battlefield(P0, &[Card::Island; 8])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::UntargetedSpell),
                ME.casts(STEPS),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                THEM.casts(Prop::Instant),
                THEM.targets(Prop::UntargetedSpell),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.has_cards(Zone::Hand, 0),
                ME.has(Zone::Graveyard, STEPS, 1),
            ]),
        Scenario::new("Three Steps Ahead whose spell target is countered still copies")
            .hand(P0, &[STEPS, Prop::UntargetedSpell])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::UntargetedSpell),
                ME.casts(STEPS),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                THEM.casts(Prop::Instant),
                THEM.targets(Prop::UntargetedSpell),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.controls(Prop::Vanilla, 2),
                ME.has(Zone::Graveyard, STEPS, 1),
            ]),
    ];
}
