//! Split second in a session: while the opponent's Krosan Grip is on the stack, the human
//! holding Counterspell could only pass or tap their Islands for mana, so the session gives
//! them no priority stop, and Grip resolves before their next decision. The same position
//! with Naturalize, which has no split second, stops them with it on the stack.

use crate::play;

use play::{Casts, Play};
use vellum_cards::names::{COUNTERSPELL, FOREST, ISLAND, KROSAN_GRIP, NATURALIZE, PORTABLE_HOLE};
use vellum_engine::TurnStep;
use vellum_scenario::{P0, P1, Scenario};
use vellum_session::protocol::{Kind, Side, ZoneName};

/// The opponent's main phase: they hold `spell` (a one-card hand) with three Forests, and the
/// human holds Counterspell with two untapped Islands and controls Portable Hole.
const fn position(spell: &'static [&'static str]) -> Scenario {
    Scenario::new("split second in a session")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[ISLAND, ISLAND, PORTABLE_HOLE])
        .hand(P0, &[COUNTERSPELL])
        .battlefield(P1, &[FOREST, FOREST, FOREST])
        .hand(P1, spell)
        .library(P0, &[ISLAND; 4])
        .library(P1, &[FOREST; 4])
}

#[test]
fn no_priority_stop_while_krosan_grip_is_on_the_stack() {
    let play = Play::against(&position(&[KROSAN_GRIP]), Some(Box::new(Casts)));
    assert!(
        play.named(KROSAN_GRIP, ZoneName::Stack, Side::OPPONENT)
            .is_empty(),
        "the human's first decision comes after Grip left the stack: {:?}",
        play.decision()
    );
    assert_eq!(
        play.named(KROSAN_GRIP, ZoneName::Graveyard, Side::OPPONENT)
            .len(),
        1
    );
    assert_eq!(
        play.named(PORTABLE_HOLE, ZoneName::Graveyard, Side::YOU)
            .len(),
        1,
        "Grip destroyed the artifact"
    );
    assert_eq!(play.named(COUNTERSPELL, ZoneName::Hand, Side::YOU).len(), 1);
}

#[test]
fn a_spell_without_split_second_stops_the_human_who_could_answer_it() {
    let play = Play::against(&position(&[NATURALIZE]), Some(Box::new(Casts)));
    assert_eq!(play.decision().kind, Kind::Priority);
    assert_eq!(
        play.named(NATURALIZE, ZoneName::Stack, Side::OPPONENT)
            .len(),
        1,
        "the human may counter Naturalize"
    );
}
