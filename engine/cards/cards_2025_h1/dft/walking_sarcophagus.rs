// Generated from the card store by `just card header`: notes go below the end marker.
//! Walking Sarcophagus {2}
//! Artifact Creature — Zombie Cat, 2/1
//!
//! Start your engines! (If you have no speed, it starts at 1. It increases once on each of your
//! turns when an opponent loses life. Max speed is 4.)
//! Max speed — This creature gets +1/+2.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WalkingSarcophagus
    .abilities(&[
        Ability::start_your_engines(),
        Ability::max_speed(Ability::static_ability(&LayerSpec {
            affected: this(),
            condition: None,
            modifications: &[Modification::ModifyPt(1, 2)],
        })),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SARCOPHAGUS: &str = Card::WalkingSarcophagus;

    /// Attacks with the Sarcophagus alone in `turn`, whose two damage and then the speed's
    /// trigger resolve before the second main phase.
    const fn attack_and_raise(turn: u16, speed: u8, life: i16) -> [Action; 4] {
        [
            ME.attacks_with(SARCOPHAGUS),
            advance_to(turn, TurnStep::PostcombatMain),
            THEM.life(life),
            ME.speed(speed),
        ]
    }

    const TURN_1: [Action; 4] = attack_and_raise(1, 2, 18);
    const TURN_3: [Action; 4] = attack_and_raise(3, 3, 16);
    const TURN_5: [Action; 4] = attack_and_raise(5, 4, 14);

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Its controller's speed becomes 1 as it enters")
            .battlefield(P0, &[Card::Island, Card::Island])
            .hand(P0, &[SARCOPHAGUS])
            .actions(&[
                ME.speed(0),
                ME.casts(SARCOPHAGUS),
                Resolve,
                ME.speed(1),
                THEM.speed(0),
                ME.pt(SARCOPHAGUS, 2, 1),
            ]),
        Scenario::new(
            "Three turns with an opponent losing life reach max speed, and it gets +1/+2",
        )
        .battlefield(P0, &[SARCOPHAGUS])
        .library(P0, &[Card::Island; 4])
        .library(P1, &[Card::Island; 4])
        .actions(&[
            ME.speed(1),
            TURN_1[0],
            TURN_1[1],
            TURN_1[2],
            TURN_1[3],
            ME.pt(SARCOPHAGUS, 2, 1),
            advance_to(3, TurnStep::PrecombatMain),
            // The land it drew could be played: it plays none.
            ME.passes(),
            TURN_3[0],
            TURN_3[1],
            TURN_3[2],
            TURN_3[3],
            ME.pt(SARCOPHAGUS, 2, 1),
            advance_to(5, TurnStep::PrecombatMain),
            // The land it drew could be played: it plays none.
            ME.passes(),
            TURN_5[0],
            TURN_5[1],
            TURN_5[2],
            TURN_5[3],
            ME.pt(SARCOPHAGUS, 3, 3),
        ]),
        Scenario::new(
            "A player losing life in an opponent's turn raises only that opponent's speed",
        )
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[SARCOPHAGUS])
        .battlefield(P1, &[SARCOPHAGUS])
        .actions(&[
            ME.speed(1),
            THEM.speed(1),
            THEM.attacks_with(SARCOPHAGUS),
            ME.answers(DecisionKind::Blocker, Pick::Done),
            advance_to(2, TurnStep::PostcombatMain),
            ME.life(18),
            THEM.speed(2),
            ME.speed(1),
        ]),
        Scenario::new("Its controller keeps their speed after it leaves the battlefield")
            .battlefield(P0, &[Card::Plains, SARCOPHAGUS])
            .hand(P0, &[Prop::Sorcery])
            .speed(P0, 2)
            .actions(&[
                ME.casts(Prop::Sorcery),
                ME.controls(SARCOPHAGUS, 0),
                ME.speed(2),
            ]),
        Scenario::new("It gets +1/+2 only at max speed")
            .battlefield(P0, &[SARCOPHAGUS])
            .battlefield(P1, &[SARCOPHAGUS])
            .speed(P0, 4)
            .speed(P1, 3)
            .actions(&[ME.pt(SARCOPHAGUS, 3, 3), THEM.pt(SARCOPHAGUS, 2, 1)]),
    ];
}
