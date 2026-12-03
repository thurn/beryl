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

    pub const SCENARIOS: &[Scenario] = &[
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
        // Brainstorm has mana value 1, the number of counters.
        Scenario::new("with one counter it counters Brainstorm")
            .interaction(&[Card::Brainstorm])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[CHALICE, Card::Brainstorm])
            .library(P0, &[Card::Island; 5])
            .actions(&[
                ME.casts(CHALICE),
                ME.x(1),
                Resolve,
                ME.casts(Card::Brainstorm),
                Resolve,
                ME.has(Zone::Graveyard, Card::Brainstorm, 1),
                ME.has_cards(Zone::Hand, 0),
            ]),
        // Cast for X=0, Chalice enters with no counters and counters spells of mana value 0.
        // Chrome Mox's mana cost is {0}.
        Scenario::new("cast for X=0 it counters Chrome Mox")
            .interaction(&[Card::ChromeMox])
            .hand(P0, &[CHALICE, Card::ChromeMox])
            .actions(&[
                ME.casts(CHALICE),
                Resolve,
                ME.counters(CHALICE, CounterKind::Charge, 0),
                ME.casts(Card::ChromeMox),
                Resolve,
                ME.has(Zone::Graveyard, Card::ChromeMox, 1),
                ME.controls(Card::ChromeMox, 0),
            ]),
        // The trigger resolves, but its counter does nothing to a spell that can't be
        // countered.
        Scenario::new("a spell paid with Cavern of Souls' mana is not countered")
            .interaction(&[Card::CavernOfSouls, Card::MotherOfRunes])
            .battlefield(P0, &[Card::Plains, Card::Plains])
            .hand(P0, &[CHALICE, Card::CavernOfSouls, Card::MotherOfRunes])
            .actions(&[
                ME.casts(CHALICE),
                ME.x(1),
                Resolve,
                ME.plays(Card::CavernOfSouls),
                ME.chooses_named("Human"),
                ME.casts(Card::MotherOfRunes),
                ME.tapped(Card::CavernOfSouls, 1),
                stack(2),
                Resolve,
                stack(1),
                Resolve,
                ME.controls(Card::MotherOfRunes, 1),
            ]),
        // Trinisphere changes what a spell costs, not its mana value, so Lightning Bolt
        // costs {2}{R} and is still countered at one counter.
        Scenario::new("a one-mana spell that costs three under Trinisphere is countered")
            .interaction(&[BOLT, Card::Trinisphere])
            .battlefield(
                P0,
                &[
                    Card::Trinisphere,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .hand(P0, &[CHALICE, BOLT])
            .actions(&[
                ME.casts(CHALICE),
                ME.x(1),
                Resolve,
                ME.casts(BOLT),
                ME.targets_player(THEM),
                ME.tapped(Card::Mountain, 6),
                Resolve,
                ME.has(Zone::Graveyard, BOLT, 1),
                THEM.life(20),
            ]),
        // Chalice must be on the battlefield when the spell is cast. Sacrificed as the
        // additional cost of Shrapnel Blast, a spell of mana value 2, it does not trigger.
        Scenario::new("sacrificed to cast a spell it does not counter that spell")
            .interaction(&[Card::ShrapnelBlast])
            .permanents(
                P0,
                &[Permanent::new(CHALICE).counters(CounterKind::Charge, 2)],
            )
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .hand(P0, &[Card::ShrapnelBlast])
            .actions(&[
                ME.casts(Card::ShrapnelBlast),
                ME.targets_player(THEM),
                ME.has(Zone::Graveyard, CHALICE, 1),
                stack(1),
                Resolve,
                THEM.life(15),
            ]),
        // Once the trigger is on the stack, Chalice leaving the battlefield does not stop it.
        Scenario::new("leaving the battlefield after it triggered it still counters the spell")
            .interaction(&[BOLT, Card::ShrapnelBlast])
            .permanents(
                P0,
                &[Permanent::new(CHALICE).counters(CounterKind::Charge, 1)],
            )
            .battlefield(P0, &[Card::Mountain, Card::Mountain, Card::Mountain])
            .hand(P0, &[BOLT, Card::ShrapnelBlast])
            .actions(&[
                ME.casts(BOLT),
                ME.targets_player(THEM),
                stack(2),
                ME.casts(Card::ShrapnelBlast),
                ME.targets_player(THEM),
                ME.has(Zone::Graveyard, CHALICE, 1),
                Resolve,
                THEM.life(15),
                Resolve,
                ME.has(Zone::Graveyard, BOLT, 1),
                THEM.life(15),
            ]),
    ];
}
