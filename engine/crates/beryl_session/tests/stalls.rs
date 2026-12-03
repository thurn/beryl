//! A player's game that passes a budget the engine ends a search's games at goes on, and the
//! session journals the budget and records it in the replay for a report of the game.

use beryl_cards::names::ISLAND;
use beryl_scenario::prelude::{P0, P1, Scenario, TurnStep};
use beryl_session::journal;
use beryl_session::protocol::{Candidate, Stall};
use beryl_session::replay::StallReport;
use serde_json::json;

use crate::play::Play;

/// The opponent's end step in turn 200, the last turn of the turn budget search plays with
/// (`Limits::DEFAULT`): under it, the game would end stalled as turn 201 began.
const LAST_TURN: &Scenario = &Scenario::new("the last turn of the default turn budget")
    .at(200, P1, TurnStep::End)
    .library(P0, &[ISLAND; 12])
    .library(P1, &[ISLAND; 12]);

/// The human's game, under a player's budgets, plays on into turn 201. The session reports the
/// turn budget once: on the game, in the journal and in the saved replay.
#[test]
fn a_players_game_past_the_turn_budget_goes_on_and_reports_it() {
    let mut play = Play::scenario(LAST_TURN);
    for _ in 0..20 {
        if play.view.turn.number > 200 {
            break;
        }
        play.choose(|c| *c == Candidate::Pass);
    }
    let journaled = journal::recent(journal::CAPACITY)
        .into_iter()
        .any(|r| r.source == "session" && r.data["reason"] == "turns" && r.data["turn"] == 201);
    assert_eq!(play.view.turn.number, 201);
    assert!(play.game.open().is_some(), "the game goes on");
    assert!(journaled, "the journal names the budget and the turn");
    let report = StallReport {
        reason: Stall::Turns,
        turn: 201,
    };
    assert_eq!(play.game.stalls(), [report]);
    let saved = serde_json::to_value(play.game.replay()).unwrap();
    assert_eq!(saved["stalls"], json!([{ "reason": "turns", "turn": 201 }]));
    // Playing on reports the budget no more.
    play.choose(|c| *c == Candidate::Pass);
    assert_eq!(play.game.stalls(), [report]);
}
