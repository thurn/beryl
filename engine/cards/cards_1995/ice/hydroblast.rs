// Generated from the card store by `just card header`: notes go below the end marker.
//! Hydroblast {U}
//! Instant
//!
//! Choose one —
//! • Counter target spell if it's red.
//! • Destroy target permanent if it's red.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Hydroblast
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &if_then(
                    Condition::Is(target(), Filter::Colors(Colors::RED)),
                    &counter(target()),
                ),
                &[TargetSpec::spell()],
            ),
            Mode::new(
                &if_then(
                    Condition::Is(target(), Filter::Colors(Colors::RED)),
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

    const BLAST: &str = Card::Hydroblast;
    const BOLT: &str = Card::LightningBolt;
    const SWIFTSPEAR: &str = Card::MonasterySwiftspear;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Hydroblast counters a red spell")
            .interaction(&[BOLT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::Mountain])
            .hand(P0, &[BLAST])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                ME.casts(BLAST),
                ME.deciding(DecisionKind::Mode, 2),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                stack(0),
                THEM.has(Zone::Graveyard, BOLT, 1),
                ME.life(20),
            ]),
        Scenario::new("Hydroblast destroys a red permanent")
            .interaction(&[SWIFTSPEAR])
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[SWIFTSPEAR])
            .hand(P0, &[BLAST])
            .actions(&[
                ME.casts(BLAST),
                ME.targets(SWIFTSPEAR),
                Resolve,
                THEM.has(Zone::Graveyard, SWIFTSPEAR, 1),
            ]),
        Scenario::new("Hydroblast can target a non-red spell without countering it")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[BLAST])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                ME.casts(BLAST),
                ME.deciding(DecisionKind::Mode, 2),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                advance_to(2, TurnStep::BeginningOfCombat),
                ME.has(Zone::Graveyard, BLAST, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Hydroblast can target a non-red permanent without destroying it")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island])
            .battlefield(P1, &[Card::Plains, Card::Island])
            .hand(P0, &[BLAST])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                ME.casts(BLAST),
                ME.deciding(DecisionKind::Mode, 2),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.targets(Card::Plains),
                advance_to(2, TurnStep::BeginningOfCombat),
                ME.has(Zone::Graveyard, BLAST, 1),
                THEM.controls(Card::Plains, 1),
            ]),
    ];
}
