use vellum_cards::decks::{DIMIR_HOGAAK, DIMIR_HOGAAK_SIDEBOARD};
use vellum_cards::{CARDS, names};
use vellum_engine::{Decklist, Format, GameTable, Outcome, Profile, Scratch, Seat, State};
use vellum_search::{Agent, Budget, GreedyAgent, Mcts, Sight};

use crate::common::play;

fn game(table: &GameTable, seed: u64, agents: &mut [impl Agent; 2]) -> Outcome {
    let mut state = State::new(table, seed, Profile::SMART).unwrap();
    let outcome = play(
        table,
        &mut state,
        &mut Scratch::new(),
        agents,
        |state, decision| {
            assert!(!decision.is_empty(), "seed {seed}: empty decision");
            state.check_invariants(table).unwrap();
        },
    );
    assert!(
        matches!(outcome, Outcome::Draw | Outcome::Win(_)),
        "seed {seed}: {outcome:?}"
    );
    outcome
}

#[test]
fn dimir_hogaak_greedy_games_finish() {
    for (seed, opponent) in [
        (
            11,
            vellum_card_names::decks::named("legacy-jeskai-control")
                .unwrap()
                .list,
        ),
        (12, DIMIR_HOGAAK),
    ] {
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            &CARDS,
            [DIMIR_HOGAAK, opponent],
            [
                DIMIR_HOGAAK_SIDEBOARD,
                if seed == 12 {
                    DIMIR_HOGAAK_SIDEBOARD
                } else {
                    &[]
                },
            ],
        )
        .unwrap();
        // Greedy scores every decision with the same policy used by rollouts.
        game(
            &table,
            seed,
            &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(&table)),
        );
    }
}

type OwnedDeck = Vec<(u8, &'static str)>;

/// Bring in all four Fatal Pushes for the games after game one.
fn sideboarded() -> (OwnedDeck, OwnedDeck) {
    let mut main = DIMIR_HOGAAK.to_vec();
    let mut side = DIMIR_HOGAAK_SIDEBOARD.to_vec();
    let main_slot = main
        .iter()
        .position(|&entry| entry == (4, names::DAZE))
        .unwrap();
    let side_slot = side
        .iter()
        .position(|&entry| entry == (4, names::FATAL_PUSH))
        .unwrap();
    std::mem::swap(&mut main[main_slot], &mut side[side_slot]);
    (main, side)
}

#[test]
fn dimir_hogaak_sideboarded_mcts_matches_finish() {
    let (postboard, remaining) = sideboarded();
    let budget = Budget {
        iterations: 2,
        trees: 1,
        parallel: false,
    };
    for mirror in [false, true] {
        let mut wins = [0; 2];
        for round in 0..3 {
            let (main, side): (&Decklist, &Decklist) = if round == 0 {
                (DIMIR_HOGAAK, DIMIR_HOGAAK_SIDEBOARD)
            } else {
                (&postboard, &remaining)
            };
            let (other_main, other_side): (&Decklist, &Decklist) = if mirror {
                (main, side)
            } else {
                (
                    vellum_card_names::decks::named("legacy-jeskai-control")
                        .unwrap()
                        .list,
                    &[],
                )
            };
            let table = GameTable::with_sideboards(
                Format::CONSTRUCTED,
                &CARDS,
                [main, other_main],
                [side, other_side],
            )
            .unwrap();
            let seed = 20 + 3 * u64::from(mirror) + round;
            let mut agents = [Seat::P0, Seat::P1].map(|seat| {
                Mcts::new(
                    &table,
                    Sight::Hidden,
                    budget,
                    2 * seed + seat.index() as u64,
                )
            });
            if let Outcome::Win(seat) = game(&table, seed, &mut agents) {
                wins[seat.index()] += 1;
                if wins[seat.index()] == 2 {
                    break;
                }
            }
        }
    }
}
