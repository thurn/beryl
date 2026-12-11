//! Commander games of three to six seats, played through the library's public API.

use std::sync::{Arc, Mutex};
use vellum_card_names::decks::COMMANDER_DECKS;

use vellum_cli::game::{Watch, commander_table, play, play_watched};
use vellum_cli::tournament::pod;
use vellum_engine::Outcome;
use vellum_search::{Budget, champion_at};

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

/// What a [`Watch`] writes, kept where the test can read it after the game.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Shared {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The app's searching opponent spends about the work it is given on a decision of a
/// four-seat Commander game. Each of its 72 trees plays at least one rollout, and a rollout to
/// the end of a four-player game of 100-card decks took about 3,500 steps, so every decision
/// spent some 250,000 steps at any budget and a game at `--work 100k` ran for hours. A
/// rollout now stops at its tree's share of the work, or 1,000 steps where that is less,
/// and the position is evaluated there: about 72,000 steps a decision at the least.
#[test]
fn the_champion_keeps_to_its_work_in_a_four_seat_game() {
    let t = commander_table(&TEST, &decks(4)).unwrap();
    let champion = champion_at(500);
    let names = [champion.as_str(), "greedy", "greedy", "greedy"];
    let log = Shared::default();
    let mut watch = Watch {
        max_turns: Some(2),
        decisions: Some(Box::new(log.clone())),
        progress: false,
    };
    play_watched(&t, 1, &names, Budget::DEFAULT, false, None, &mut watch).unwrap();
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    // Columns: seat, turn, wall time, work, legal actions and kind.
    let searched: Vec<u64> = (text.lines().skip(1))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|cols| cols[0] == "0" && !cols[3].is_empty())
        .map(|cols| cols[3].parse().unwrap())
        .collect();
    assert!(
        !searched.is_empty(),
        "the champion searched nothing:\n{text}"
    );
    for work in searched {
        assert!(work < 150_000, "a decision spent {work} steps:\n{text}");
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
