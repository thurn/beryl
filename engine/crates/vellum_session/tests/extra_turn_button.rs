//! The pass button at an end step before an extra turn: its words say whose turn comes next,
//! not only whose turn it is now.

use vellum_cards::names::{CAPTURE_OF_JINGZHOU, ISLAND};
use vellum_scenario::prelude::{ME, P0, P1, Resolve, Scenario, TurnStep};
use vellum_session::protocol::{Candidate, Side};

use crate::{common, play::Play};

/// Capture of Jingzhou, cast by the first player on their first turn: "Take an extra turn
/// after this one." ([CR 500.7](https://yawgatog.com/resources/magic-rules/#R5007): "The
/// most recently created turn will be taken first.").
const CAST: &Scenario = &Scenario::new("an extra turn is queued")
    .at(1, P0, TurnStep::PrecombatMain)
    .hand(P0, &[CAPTURE_OF_JINGZHOU])
    .battlefield(P0, &[ISLAND; 5])
    .library(P0, &[ISLAND; 12])
    .library(P1, &[ISLAND; 12])
    .actions(&[ME.casts(CAPTURE_OF_JINGZHOU), Resolve]);

/// Both seats' views say whose turn follows: after the cast, the caster's own again, and
/// once the extra turn has begun, the other side's.
#[test]
fn each_seat_sees_whose_turn_comes_next() {
    let views = common::views(CAST, |_, _, _| {});
    let [mine, theirs] = views.last().expect("a view");
    assert_eq!(mine.turn.number, 1);
    assert_eq!(mine.turn.next_active, Some(Side::You));
    assert_eq!(theirs.turn.next_active, Some(Side::Opponent));
    let first = &views[0];
    assert_eq!(first[0].turn.next_active, Some(Side::Opponent));
    assert_eq!(first[1].turn.next_active, Some(Side::You));
}

/// Where passing ends a turn with an extra turn queued for its own player, the viewer's
/// button says "End Turn" over "To My Turn", not "To Opponent's Turn"; with none queued it
/// still says "To Opponent's Turn".
#[test]
fn the_end_button_names_the_next_turns_owner() {
    let end = |scenario: &Scenario, cast: bool| {
        let mut play = Play::scenario(scenario);
        if cast {
            play.choose(|c| matches!(c, Candidate::Cast { .. }));
        }
        let mut guard = 0;
        while !play.prompt().contains("End Turn") && guard < 30 {
            play.choose(|c| *c == Candidate::Pass);
            guard += 1;
        }
        play.prompt()
    };
    let queued = end(
        &Scenario::new("queued")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[CAPTURE_OF_JINGZHOU, ISLAND])
            .battlefield(P0, &[ISLAND; 5])
            .library(P0, &[ISLAND; 12])
            .library(P1, &[ISLAND; 12]),
        true,
    );
    assert!(queued.contains("End Turn | To My Turn"), "{queued}");
    let plain = end(
        &Scenario::new("plain")
            .at(1, P0, TurnStep::PrecombatMain)
            .hand(P0, &[ISLAND])
            .battlefield(P0, &[ISLAND; 5])
            .library(P0, &[ISLAND; 12])
            .library(P1, &[ISLAND; 12]),
        false,
    );
    assert!(plain.contains("End Turn | To Opponent's Turn"), "{plain}");
}
