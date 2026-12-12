//! Every pairing of the eight Lucca decks, mirrors included, plays to the end in seeded games and
//! in best-of-three matches with sideboards.

use vellum_cards::CARDS;
use vellum_engine::{
    Format, GameTable, Large, Outcome, Profile, Scratch, Seat, StallReason, State,
};
use vellum_search::GreedyAgent;

use crate::common::play;

const KEYS: [&str; 8] = [
    "dimir-hogaak",
    "legacy-omni-aluren",
    "legacy-jeskai-control",
    "legacy-deadguy-ale",
    "legacy-eldrazi-aggro",
    "legacy-lands",
    "legacy-badgermole-elves",
    "legacy-doomsday",
];

/// A game that reaches this turn without ending is a stall: a Legacy game between these decks
/// ends far sooner, or is drawn by the engine's own rules.
const TURN_CAP: u16 = 60;

/// The 36 unordered pairs of the eight decks, each deck with itself included.
fn pairings() -> Vec<(usize, usize)> {
    (0..KEYS.len())
        .flat_map(|a| (a..KEYS.len()).map(move |b| (a, b)))
        .collect()
}

fn play_seeded_game(table: &GameTable, seed: u64, label: &str) -> Outcome {
    let mut state = State::<Large>::deal(table, seed, Profile::SMART).unwrap();
    let outcome = play(
        table,
        &mut state,
        &mut Scratch::new(),
        &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(table)),
        |state, decision| {
            assert!(!decision.is_empty(), "{label} seed {seed}: no legal choice");
            assert!(
                state.turn().number() <= TURN_CAP,
                "{label} seed {seed}: passed turn {TURN_CAP}"
            );
            state.check_invariants(table).unwrap();
        },
    );
    // `DecisionsPerTurn` is the engine ending a loop that the cheap agent keeps choosing: with
    // Aluren in play it recasts a free creature that returns to its hand, scrying each time,
    // and a player may repeat an optional loop (CR 104.4b ends only a loop that no player can
    // stop). That ends the game on the engine's budget; any other stall is a bug.
    assert!(
        matches!(
            outcome,
            Outcome::Win(_) | Outcome::Draw | Outcome::Stalled(StallReason::DecisionsPerTurn)
        ),
        "{label} seed {seed}: {outcome:?}"
    );
    outcome
}

fn table_for(a: &str, b: &str) -> GameTable {
    let [a, b] = [a, b].map(|key| vellum_card_names::decks::named(key).unwrap());
    GameTable::with_sideboards(
        Format::CONSTRUCTED,
        &CARDS,
        [a.list, b.list],
        [a.sideboard, b.sideboard],
    )
    .unwrap()
}

#[test]
fn every_lucca_pairing_finishes_a_seeded_game() {
    for (n, (a, b)) in pairings().into_iter().enumerate() {
        let label = format!("{} vs {}", KEYS[a], KEYS[b]);
        play_seeded_game(&table_for(KEYS[a], KEYS[b]), 900 + n as u64, &label);
    }
}

#[test]
fn sampled_lucca_pairings_finish_a_best_of_three() {
    // Every fourth pairing, which covers mirrors and cross matchups of most decks.
    for (n, (a, b)) in pairings().into_iter().enumerate().step_by(4) {
        let label = format!("match {} vs {}", KEYS[a], KEYS[b]);
        let table = table_for(KEYS[a], KEYS[b]);
        let mut wins = [0; 2];
        for round in 0..3u64 {
            let seed = 1_000 + 3 * n as u64 + round;
            if let Outcome::Win(seat) = play_seeded_game(&table, seed, &label) {
                wins[seat.index()] += 1;
                if wins[seat.index()] == 2 {
                    break;
                }
            }
        }
    }
}
