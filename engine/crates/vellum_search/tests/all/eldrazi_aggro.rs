use vellum_card_names::decks::{ELDRAZI_AGGRO, ELDRAZI_AGGRO_SIDEBOARD};
use vellum_cards::{CARDS, names};
use vellum_engine::{Decklist, Format, GameTable, Outcome, Profile, Scratch, Seat, State};
use vellum_search::{Agent, Budget, GreedyAgent, Mcts, Sight};

use crate::common::{agents, play};

fn game(table: &GameTable, seed: u64, players: &mut [impl Agent; 2]) -> Outcome {
    let mut state = State::new(table, seed, Profile::SMART).unwrap();
    let outcome = play(
        table,
        &mut state,
        &mut Scratch::new(),
        players,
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
fn eldrazi_aggro_random_and_greedy_games_finish() {
    for (seed, opponent) in [
        (
            31,
            vellum_card_names::decks::named("legacy-jeskai-control")
                .unwrap()
                .list,
        ),
        (32, ELDRAZI_AGGRO),
    ] {
        let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [ELDRAZI_AGGRO, opponent]).unwrap();
        game(&table, seed, &mut agents(seed));
        game(
            &table,
            seed,
            &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(&table)),
        );
    }
}

#[test]
fn eldrazi_aggro_sideboarded_mcts_matches_finish() {
    let mut postboard = ELDRAZI_AGGRO.to_vec();
    let mut remaining = ELDRAZI_AGGRO_SIDEBOARD.to_vec();
    // Exchange two aggressive threats for removal after the first game.
    let main_slot = postboard
        .iter()
        .position(|&entry| entry == (2, names::ELDRAZI_OBLIGATOR))
        .unwrap();
    let side_slot = remaining
        .iter()
        .position(|&entry| entry == (2, names::DISMEMBER))
        .unwrap();
    std::mem::swap(&mut postboard[main_slot], &mut remaining[side_slot]);

    let budget = Budget {
        iterations: 2,
        trees: 1,
        parallel: false,
    };
    for mirror in [false, true] {
        let mut wins = [0; 2];
        for round in 0..3 {
            let (main, side): (&Decklist, &Decklist) = if round == 0 {
                (ELDRAZI_AGGRO, ELDRAZI_AGGRO_SIDEBOARD)
            } else {
                (&postboard, &remaining)
            };
            let (other_main, other_side): (&Decklist, &Decklist) = if mirror {
                (main, side)
            } else {
                (
                    vellum_card_names::decks::named("dimir-hogaak")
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
            let seed = 40 + 3 * u64::from(mirror) + round;
            let mut players = [Seat::P0, Seat::P1].map(|seat| {
                Mcts::new(
                    &table,
                    Sight::Hidden,
                    budget,
                    2 * seed + seat.index() as u64,
                )
            });
            if let Outcome::Win(seat) = game(&table, seed, &mut players) {
                wins[seat.index()] += 1;
                if wins[seat.index()] == 2 {
                    break;
                }
            }
        }
    }
}
