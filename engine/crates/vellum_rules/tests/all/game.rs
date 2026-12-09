//! Whole-game determinism, the starting player, and the engine's turn and search budgets.

use super::{LANDS, MIXED, fingerprint, land_go, play, table};
use crate::facade::profile::Limits;
use crate::facade::{Choice, DecisionKind, Decklist, Opt, Outcome, Profile, StallReason, State};
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// Plays a land-and-pass game, returning the outcome, the final state and the state hash at
/// every decision.
fn land_and_pass(decks: [&Decklist; 2], seed: u64, profile: Profile) -> (Outcome, State, Vec<u64>) {
    let t = table(decks);
    let mut s = State::new(&t, seed, profile).unwrap();
    let mut hashes = Vec::new();
    let outcome = play(&t, &mut s, land_go, |s, _| hashes.push(fingerprint(s)));
    (outcome, s, hashes)
}

#[test]
fn one_seed_reproduces_the_game_hash_for_hash() {
    for profile in [Profile::EXACT, Profile::SMART] {
        let (a_outcome, a, a_hashes) = land_and_pass([MIXED, LANDS], 7, profile);
        let (b_outcome, b, b_hashes) = land_and_pass([MIXED, LANDS], 7, profile);
        assert_eq!(a_outcome, b_outcome);
        assert_eq!(a_hashes, b_hashes);
        assert_eq!(fingerprint(&a), fingerprint(&b));
        let (_, _, other_seed) = land_and_pass([MIXED, LANDS], 8, profile);
        assert_ne!(a_hashes, other_seed);
    }
}

#[test]
fn choosing_to_draw_makes_the_other_player_start() {
    let t = table([LANDS, LANDS]);
    let mut s = State::new(&t, 1, Profile::EXACT).unwrap();
    let mut chooser = None;
    let outcome = play(
        &t,
        &mut s,
        |obs, d| {
            if d.kind == DecisionKind::PlayOrDraw {
                chooser = Some(obs.viewer());
                assert_eq!(d.candidates.option(Choice(1)), Some(Opt::Draw));
                return Choice(1);
            }
            land_go(obs, d)
        },
        |_, _| {},
    );
    let starting = chooser.unwrap().opponent();
    assert_eq!(s.turn().starting_player(), starting);
    assert_eq!(outcome, Outcome::Win(starting));
}

#[test]
fn a_game_past_its_turn_budget_stalls() {
    let t = table([LANDS, LANDS]);
    let profile = Profile {
        limits: Limits {
            turns: 10,
            ..Limits::DEFAULT
        },
        ..Profile::EXACT
    };
    let mut s = State::new(&t, 0, profile).unwrap();
    let outcome = play(&t, &mut s, land_go, |_, _| {});
    assert_eq!(outcome, Outcome::Stalled(StallReason::Turns));
    assert_eq!(s.turn().number(), 10);
}

#[test]
fn search_keeps_the_default_budgets_until_a_player_game_passes_them() {
    let d = Limits::DEFAULT;
    assert_eq!(Limits::search(0, 0), d);
    assert_eq!(Limits::search(199, 499), d);
    let past = Limits::search(250, 600);
    assert_eq!(past.turns, 450);
    assert_eq!(past.decisions_per_turn, 1_100);
    assert_eq!(past.state_based_iterations, d.state_based_iterations);
    assert_eq!(
        Limits::search(u16::MAX, u16::MAX),
        Limits {
            state_based_iterations: d.state_based_iterations,
            ..Limits::PLAYER
        }
    );
    assert_eq!(
        Limits::PLAYER.state_based_iterations,
        d.state_based_iterations
    );
}

/// A decision the engine answers by itself counts toward the per-turn decision budget, so a
/// run of them stalls the game even when the players are offered almost nothing.
///
/// No permanent is built here that returns the game to a forced decision with nothing
/// resolving: every silent decision the engine makes either passes priority, which moves the
/// game on to a resolution or the next step, or answers a choice made while casting, resolving
/// or putting triggers on the stack, which itself ends in a resolution. So the test counts
/// through `next` instead: under the exact stops, a land-and-pass game's lone priority passes
/// are answered silently, and with a budget of a few decisions the game stalls in a turn in
/// which fewer decisions than the budget were offered.
#[test]
fn silently_answered_decisions_count_toward_the_turn_budget() {
    const BUDGET: u16 = 4;
    let t = table([LANDS, LANDS]);
    let profile = Profile {
        limits: Limits {
            decisions_per_turn: BUDGET,
            ..Limits::DEFAULT
        },
        ..Profile::EXACT
    };
    let mut s = State::new(&t, 0, profile).unwrap();
    // The turn number and the decisions offered in it, as of the last decision offered.
    let mut offered = (u16::MAX, 0u16);
    let outcome = play(&t, &mut s, land_go, |s, _| {
        let turn = s.turn().number();
        offered = if offered.0 == turn {
            (turn, offered.1 + 1)
        } else {
            (turn, 1)
        };
    });
    assert_eq!(outcome, Outcome::Stalled(StallReason::DecisionsPerTurn));
    assert_eq!(s.budgets().decisions, BUDGET);
    let in_last_turn = if offered.0 == s.turn().number() {
        offered.1
    } else {
        0
    };
    assert!(
        in_last_turn < BUDGET,
        "{in_last_turn} decisions were offered in the turn that stalled",
    );
}
