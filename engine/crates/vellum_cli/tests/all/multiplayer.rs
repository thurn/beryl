//! Commander games of three to six seats, played through the library's public API.

use vellum_card_names::decks::COMMANDER_DECKS;
use vellum_cli::game::{commander_table, play};
use vellum_cli::tournament::pod;
use vellum_engine::Outcome;
use vellum_search::Budget;

use crate::common::TEST;

/// The decks of a pod of `seats`: the four test-bed decks, repeated for a bigger pod.
fn decks(seats: usize) -> Vec<String> {
    (0..seats)
        .map(|i| COMMANDER_DECKS[i % COMMANDER_DECKS.len()].to_owned())
        .collect()
}

/// A game of `seats` greedy agents ends with a win or a draw, never a stall.
fn ends(seats: usize, seed: u64) {
    let t = commander_table(&TEST, &decks(seats)).unwrap();
    let names = vec!["greedy"; seats];
    let played = play(&t, seed, &names, Budget::DEFAULT, true, None).unwrap();
    assert!(
        matches!(played.outcome, Outcome::Win(_) | Outcome::Draw),
        "{seats} seats, seed {seed}: {:?}",
        played.outcome
    );
}

#[test]
fn four_seat_games_end_with_a_win_or_a_draw() {
    for seed in 1..=3 {
        ends(4, seed);
    }
}

#[test]
fn a_three_seat_game_ends() {
    ends(3, 1);
}

#[test]
fn a_six_seat_game_ends() {
    ends(6, 1);
}

/// Each game's winner is credited to the agent that sat in its seat, and every game's point
/// goes to somebody.
#[test]
fn a_four_seat_tournament_reports_wins_per_agent() {
    let agents: Vec<String> = vec!["greedy".to_owned(); 4];
    let r = pod::run(&TEST, &agents, None, 2, 1, Budget::DEFAULT, false).unwrap();
    assert_eq!((r.seats, r.games, r.entrants.len()), (4, 2, 4));
    let wins: u32 = r.entrants.iter().map(|e| e.wins).sum();
    let score: f64 = r.entrants.iter().map(|e| e.score).sum();
    assert_eq!(wins + r.draws + r.stalls, 2, "{r:?}");
    assert!((score - f64::from(2 - r.stalls)).abs() < 1e-9, "{r:?}");
}

#[test]
fn a_pod_needs_commander_decks() {
    assert!(commander_table(&TEST, &decks(1)).is_err());
    assert!(commander_table(&TEST, &vec!["forgetful-fish".to_owned(); 2]).is_err());
}
