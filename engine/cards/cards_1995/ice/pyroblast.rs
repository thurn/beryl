// Generated from the card store by `just card header`: notes go below the end marker.
//! Pyroblast {R}
//! Instant
//!
//! Choose one —
//! • Counter target spell if it's blue.
//! • Destroy target permanent if it's blue.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Pyroblast
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &if_then(
                    Condition::Is(target(), Filter::Colors(Colors::BLUE)),
                    &counter(target()),
                ),
                &[TargetSpec::spell()],
            ),
            Mode::new(
                &if_then(
                    Condition::Is(target(), Filter::Colors(Colors::BLUE)),
                    &destroy(target()),
                ),
                &[TargetSpec::permanent(Filter::Any)],
            ),
        ],
        spree: false,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BLAST: &str = Card::Pyroblast;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Pyroblast counters a blue spell")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[BLAST])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                ME.casts(BLAST),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                stack(0),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("Pyroblast destroys a blue permanent")
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Prop::Vanilla])
            .hand(P0, &[BLAST])
            .actions(&[
                ME.casts(BLAST),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("Pyroblast can target Lightning Bolt and resolves without countering it")
            .interaction(&[Card::LightningBolt])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Card::Mountain])
            .hand(P0, &[BLAST])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets_player(ME),
                ME.casts(BLAST),
                ME.deciding(DecisionKind::Mode, 2),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                advance_to(2, TurnStep::BeginningOfCombat),
                ME.has(Zone::Graveyard, BLAST, 1),
                THEM.has(Zone::Graveyard, Card::LightningBolt, 1),
                ME.life(17),
            ]),
        Scenario::new("Pyroblast can target a Plains and resolves without destroying it")
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Card::Plains, Prop::Vanilla])
            .hand(P0, &[BLAST])
            .actions(&[
                ME.casts(BLAST),
                ME.deciding(DecisionKind::Target, 3),
                ME.targets(Card::Plains),
                Resolve,
                ME.has(Zone::Graveyard, BLAST, 1),
                THEM.controls(Card::Plains, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
    ];
}
