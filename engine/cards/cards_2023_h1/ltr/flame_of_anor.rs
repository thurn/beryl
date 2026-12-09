// Generated from the card store by `just card header`: notes go below the end marker.
//! Flame of Anor {1}{U}{R}
//! Instant
//!
//! Choose one. If you control a Wizard as you cast this spell, you may choose two instead.
//! • Target player draws two cards.
//! • Destroy target artifact.
//! • Flame of Anor deals 5 damage to target creature.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FlameOfAnor
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: Some(&ExtraModes {
            condition: exists(&permanents(Filter::All(&[
                yours(),
                Filter::Subtype(Subtype::Wizard),
            ]))),
            max: 2,
            optional: true,
        }),
        modes: &[
            Mode::new(&draw(target_player(), 2), &[TargetSpec::player()]),
            Mode::new(
                &destroy(target()),
                &[TargetSpec::permanent(Filter::Types(Types::ARTIFACT))],
            ),
            Mode::new(
                &Effect::DealDamage {
                    to: Recipients::Permanents(target()),
                    amount: Amount::Fixed(5),
                },
                &[TargetSpec::creature()],
            ),
        ],
        spree: false,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::FlameOfAnor;
    const WIZARD: &str = Card::TamiyoInquisitiveStudent;
    const BOLT: &str = Card::LightningBolt;
    const MOTHER: &str = Card::MotherOfRunes;
    const UNSUMMON: &str = Card::Unsummon;
    const ARTIFACT: &str = Prop::Artifact;
    const CREATURE: &str = Prop::GreenWhiteCreature;
    const FIVE_TOUGHNESS: Permanent = Permanent::new(CREATURE).counters(CounterKind::PlusOne, 2);
    const LANDS: &[&str] = &[Card::Island, Card::Mountain, Card::Plains];
    const DRAW: Action = ME.has(Zone::Hand, Card::Plains, 2);

    const BASE: Scenario = Scenario::setup()
        .hand(P0, &[SPELL])
        .battlefield(P0, LANDS)
        .library(P0, &[Card::Plains; 4])
        .battlefield(P1, &[ARTIFACT])
        .permanents(P1, &[FIVE_TOUGHNESS]);
    const WITH_WIZARD: Scenario = BASE
        .interaction(&[WIZARD])
        .battlefield(P0, &[Card::Island, Card::Mountain, Card::Plains, WIZARD]);

    const fn mode(n: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: n as u64 })
    }

    pub const SCENARIOS: &[Scenario] = &[
        BASE.titled("Without a Wizard, Flame of Anor can draw two cards")
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                ME.targets_player(ME),
                Resolve,
                DRAW,
                THEM.controls(ARTIFACT, 1),
                THEM.controls(CREATURE, 1),
            ]),
        BASE.titled("Without a Wizard, Flame of Anor can destroy an artifact")
            .actions(&[
                ME.casts(SPELL),
                mode(1),
                Resolve,
                THEM.controls(ARTIFACT, 0),
                THEM.controls(CREATURE, 1),
            ]),
        BASE.titled("Without a Wizard, Flame of Anor can deal five damage")
            .actions(&[
                ME.casts(SPELL),
                mode(2),
                Resolve,
                THEM.controls(ARTIFACT, 1),
                THEM.controls(CREATURE, 0),
            ]),
        WITH_WIZARD
            .titled("With a Wizard, Flame of Anor draws two and deals five")
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                mode(2),
                ME.targets_player(ME),
                ME.targets(CREATURE),
                Resolve,
                DRAW,
                THEM.controls(CREATURE, 0),
            ]),
        WITH_WIZARD
            .titled("With a Wizard, Flame of Anor can stop after choosing draw")
            .battlefield(
                P0,
                &[Card::Island, Card::Mountain, Card::Plains, WIZARD, ARTIFACT],
            )
            .battlefield(P1, &[])
            .permanents(P1, &[])
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                ME.answers(DecisionKind::Mode, Pick::Pass),
                ME.targets_player(ME),
                Resolve,
                DRAW,
                ME.controls(ARTIFACT, 1),
                ME.controls(WIZARD, 1),
            ]),
        WITH_WIZARD
            .titled("Flame of Anor finishes after draw when no other mode is legal")
            .interaction(&[WIZARD, MOTHER, UNSUMMON])
            .hand(P0, &[SPELL, UNSUMMON])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Mountain,
                    Card::Plains,
                    WIZARD,
                    MOTHER,
                ],
            )
            .battlefield(P1, &[])
            .permanents(P1, &[])
            .actions(&[
                ME.activates(MOTHER, 0),
                ME.targets(WIZARD),
                Resolve,
                ME.chooses_color(Colors::BLUE),
                ME.casts(UNSUMMON),
                Resolve,
                ME.has(Zone::Hand, MOTHER, 1),
                ME.casts(SPELL),
                ME.targets_player(ME),
                Resolve,
                DRAW,
                ME.controls(WIZARD, 1),
            ]),
        WITH_WIZARD
            .titled("Flame of Anor resolves both modes after its Wizard dies")
            .interaction(&[WIZARD, BOLT])
            .hand(P0, &[SPELL, Prop::Instant])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Mountain,
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    WIZARD,
                ],
            )
            .battlefield(P1, &[Card::Mountain, ARTIFACT])
            .hand(P1, &[BOLT])
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                mode(2),
                ME.targets_player(ME),
                ME.targets(CREATURE),
                ME.passes(),
                THEM.casts(BOLT),
                THEM.targets(WIZARD),
                Resolve,
                ME.controls(WIZARD, 0),
                Resolve,
                DRAW,
                THEM.controls(CREATURE, 0),
            ]),
    ];
}
