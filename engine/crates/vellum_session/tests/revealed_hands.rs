//! What the caster of a hand-reveal spell sees of the revealed hand. Matching Arena, a hand
//! the caster picks a card from is shown in the chooser only, and none of it is held up in the
//! Revealed Cards pile: after Thoughtseize's pick, Arena's table has no pile
//! (`3SEgIYXJgdQ` 6:32.0 and `SswBO8aOOgc` 28:06.0). Before this was so, a hand revealed by
//! Thought-Knot Seer stayed in the pile until the player closed it.

use crate::play::Play;

use vellum_cards::names::{COUNTERSPELL, PLAINS, PORTABLE_HOLE, SWAMP, THOUGHTSEIZE};
use vellum_scenario::prelude::{P0, P1, Scenario, TurnStep};
use vellum_session::protocol::{Candidate, Kind, Side, ZoneName};
use vellum_session::{CandidateIndex, Status};

const THOUGHTSEIZE_HAND: Scenario = Scenario::new("Thoughtseize reveals a two-spell hand")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[THOUGHTSEIZE])
    .battlefield(P0, &[SWAMP])
    .hand(P1, &[COUNTERSPELL, PORTABLE_HOLE, PLAINS])
    .library(P0, &[PLAINS; 4])
    .library(P1, &[PLAINS; 4]);

/// Answers the human's open decision with the candidate `wanted` names, and returns the
/// scripts of every view up to their next decision, with the play at that decision.
fn answer(play: &mut Play, wanted: impl Fn(&Candidate) -> bool) -> Vec<String> {
    let decision = play.decision();
    let index = (decision.candidates.iter())
        .position(|c| wanted(&c.option))
        .unwrap_or_else(|| panic!("no such candidate among {:?}", decision.candidates));
    let answer = (play.game)
        .answer(decision.id, CandidateIndex(index as u16))
        .unwrap();
    play.game.choose(answer);
    let mut scripts = Vec::new();
    while let Some(view) = play.game.next_view() {
        scripts.extend(view.script.as_ref().map(ToString::to_string));
        play.view = view;
    }
    scripts
}

#[test]
fn a_hand_the_caster_picks_from_is_not_held_up_in_revealed_cards() {
    let mut play = Play::scenario(&THOUGHTSEIZE_HAND);
    let mut scripts = answer(&mut play, |c| matches!(c, Candidate::Cast { .. }));
    let opponent = Candidate::Player {
        player: Side::OPPONENT,
    };
    if play
        .decision()
        .candidates
        .iter()
        .any(|c| c.option == opponent)
    {
        scripts.extend(answer(&mut play, |c| *c == opponent));
    }
    while play.decision().kind == Kind::Priority {
        scripts.extend(answer(&mut play, |c| *c == Candidate::Pass));
    }
    let hole = play.named(PORTABLE_HOLE, ZoneName::Hand, Side::OPPONENT)[0];
    assert!(
        (play.decision().candidates.iter()).any(|c| c.option == Candidate::Object { slot: hole }),
        "Thoughtseize asks for a card of the revealed hand: {:?}",
        play.decision().candidates
    );
    scripts.extend(answer(&mut play, |c| {
        *c == Candidate::Object { slot: hole }
    }));
    assert!(
        !matches!(play.view.status, Status::Deciding { .. })
            || play.decision().kind == Kind::Priority,
        "the pick ends Thoughtseize"
    );
    let all = scripts.join("\n");
    assert!(
        !all.contains("showcase"),
        "the revealed hand is shown by the chooser, not the Revealed Cards pile:\n{all}"
    );
    assert!(
        all.contains("(Portable Hole) hand>graveyard"),
        "the picked card is discarded:\n{all}"
    );
}
