// Generated from the card store by `just card header`: notes go below the end marker.
//! Chalice of the Void {X}{X}
//! Artifact
//!
//! This artifact enters with X charge counters on it.
//! Whenever a player casts a spell with mana value equal to the number of charge counters on this
//! artifact, counter that spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ChaliceOfTheVoid
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &Amount::X,
        )),
        Ability::triggered(&Trigger::casts(
            each_player(),
            Filter::ManaValueIs(&Amount::Counters(Objects::This, CounterKind::Charge)),
        ))
        .effect(&counter(Objects::TriggeredOn)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CHALICE: &str = Card::ChaliceOfTheVoid;
    const BOLT: &str = Card::LightningBolt;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("cast for X=1 it counters a one-mana spell of each player")
                .interaction(&[BOLT])
                .battlefield(
                    P0,
                    &[
                        Card::Mountain,
                        Card::Mountain,
                        Card::Mountain,
                        Card::Mountain,
                    ],
                )
                .battlefield(P1, &[Card::Mountain])
                .hand(P0, &[CHALICE, BOLT])
                .hand(P1, &[BOLT])
                .actions(&[
                    ME.casts(CHALICE),
                    ME.x(1),
                    Resolve,
                    ME.counters(CHALICE, CounterKind::Charge, 1),
                    ME.casts(BOLT),
                    ME.targets_player(THEM),
                    // Its trigger is above the spell and counters it.
                    Resolve,
                    ME.has(Zone::Graveyard, BOLT, 1),
                    THEM.life(20),
                    advance_to(2, TurnStep::PrecombatMain),
                    THEM.passes(),
                    THEM.casts(BOLT),
                    THEM.targets_player(ME),
                    Resolve,
                    THEM.has(Zone::Graveyard, BOLT, 1),
                    ME.life(20),
                ]),
        ];
}
