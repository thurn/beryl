// Generated from the card store by `just card header`: notes go below the end marker.
//! Orcish Bowmasters {1}{B}
//! Creature — Orc Archer, 1/1
//!
//! Flash
//! When this creature enters and whenever an opponent draws a card except the first one they draw
//! in each of their draw steps, this creature deals 1 damage to any target. Then amass Orcs 1.
// End of the generated card header.

use crate::prelude::*;

static DAMAGE_AND_AMASS: Effect =
    sequence(&[deal_damage_to_any_target(1), amass(crate::tokens::ORCS, 1)]);

pub static CARD: CardDef = Printed::OrcishBowmasters
    .keywords(Keywords::FLASH)
    .abilities(&[
        when_enters(&DAMAGE_AND_AMASS).target(&TargetSpec::any_target()),
        Ability::triggered(&Trigger::draws(each_opponent()).except_first_in_draw_step())
            .effect(&DAMAGE_AND_AMASS)
            .target(&TargetSpec::any_target())
            .in_paragraph_before(),
    ])
    .card()
    .creating(&[&crate::tokens::ORC_ARMY]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BOWMASTERS: &str = Card::OrcishBowmasters;
    const ARMY: &str = crate::tokens::ORC_ARMY.name;
    const BRAINSTORM: &str = Card::Brainstorm;
    const JACE: &str = Card::JaceVrynsProdigy;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Flash in Bowmasters and target your own creature")
            .at(2, P1, TurnStep::End)
            .hand(P0, &[BOWMASTERS])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Prop::Vanilla])
            .actions(&[
                ME.casts(BOWMASTERS),
                Resolve,
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.controls(ARMY, 1),
                ME.token_pt(ARMY, 1, 1),
                ME.counters(ARMY, CounterKind::PlusOne, 1),
                THEM.life(20),
                advance_to(3, TurnStep::PrecombatMain),
            ]),
        Scenario::new("The first draw is exempt and the second draw in the step triggers")
            .interaction(&[JACE])
            .at(2, P1, TurnStep::Upkeep)
            .battlefield(P0, &[BOWMASTERS])
            .battlefield(P1, &[JACE])
            .library(P1, &[Card::Island, Card::Swamp, Card::Plains])
            .actions(&[
                THEM.passes(),
                THEM.has(Zone::Hand, Card::Island, 1),
                ME.controls(ARMY, 0),
                THEM.life(20),
                THEM.activates(JACE, 0),
                Resolve,
                THEM.picks(Card::Swamp),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.controls(ARMY, 1),
                ME.counters(ARMY, CounterKind::PlusOne, 1),
            ]),
        Scenario::new("An opponent's Brainstorm triggers three times and grows the same Army")
            .interaction(&[BRAINSTORM])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[BOWMASTERS])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[BRAINSTORM])
            .library(P1, &[Card::Plains, Card::Swamp, Card::Mountain])
            .actions(&[
                THEM.casts(BRAINSTORM),
                Resolve,
                THEM.picks(Card::Plains),
                THEM.picks(Card::Swamp),
                ME.targets_player(THEM),
                ME.targets_player(THEM),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.controls(ARMY, 1),
                ME.token_pt(ARMY, 1, 1),
                Resolve,
                THEM.life(18),
                ME.controls(ARMY, 1),
                ME.token_pt(ARMY, 2, 2),
                Resolve,
                THEM.life(17),
                ME.controls(ARMY, 1),
                ME.token_pt(ARMY, 3, 3),
                ME.counters(ARMY, CounterKind::PlusOne, 3),
            ]),
        Scenario::new("Orcish Bowmasters with Doubling Season doubles the Army's +1/+1 counters")
            .interaction(&[Card::DoublingSeason])
            .battlefield(P0, &[Card::DoublingSeason, Card::Swamp, Card::Swamp])
            .hand(P0, &[BOWMASTERS])
            .actions(&[
                ME.casts(BOWMASTERS),
                Resolve,
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.controls(ARMY, 1),
                ME.token_pt(ARMY, 2, 2),
                ME.counters(ARMY, CounterKind::PlusOne, 2),
            ]),
        Scenario::new("Orcish Bowmasters under Humility does not trigger")
            .interaction(&[Card::Humility, BRAINSTORM])
            .battlefield(P0, &[Card::Humility, Card::Swamp, Card::Swamp])
            .hand(P0, &[BOWMASTERS])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[BRAINSTORM])
            .library(
                P1,
                &[Card::Plains, Card::Swamp, Card::Mountain, Card::Island],
            )
            .actions(&[
                ME.casts(BOWMASTERS),
                Resolve,
                stack(0),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(BRAINSTORM),
                Resolve,
                THEM.picks(Card::Swamp),
                THEM.picks(Card::Mountain),
                stack(0),
                ME.controls(ARMY, 0),
            ]),
    ];
}
