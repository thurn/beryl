//! A seeded game of the Badgermole Elves mirror is played to its end with navigation
//! events only, as a player with a keyboard or a controller would, with every generic interface
//! check and the reachability check run on every tick. It is in this crate because the live
//! session that plays the opponent is.
//!
//! `Autoplay::play` returns `Ok` only once the session shows the game over, so each test that
//! gets a `Finished` has played the whole game. Each game takes under 8,000 ticks: the
//! navigation-only policy (`autoplay::nav`) attacks and aims its attackers, so the game ends on
//! about turn 20 rather than when a library runs out.

use vellum_client::autoplay::{Autoplay, REGULAR_WINDOW, Run, Start};
use vellum_session::Seat;

/// The seeded run both tests play: the Badgermole Elves mirror, seed 1, the regular window.
fn run() -> Run {
    Run {
        seed: 1,
        start: Start::Deck {
            deck: "legacy-badgermole-elves".to_owned(),
        },
        seat: Seat::P0,
        size: REGULAR_WINDOW,
    }
}

#[test]
fn a_seeded_game_is_played_to_game_over_with_navigation_events_only() {
    match Autoplay::new(run())
        .navigating()
        .checking(Box::new(game_probe::agent::check))
        .play()
    {
        Ok(finished) => {
            assert!(
                finished.turn > 5,
                "the game ended on turn {}",
                finished.turn
            );
            let other = (finished.actions.iter()).find(|line| !line.contains(": nav "));
            assert!(
                other.is_none(),
                "an action is not a navigation event: {other:?}"
            );
        }
        Err(failure) => panic!("{failure}"),
    }
}

/// The same seeded game as `a_seeded_game_is_played_to_game_over_with_navigation_events_only`,
/// with the same policy, played with controller events: south, east and north for confirm, cancel
/// and primary, d-pad and left-stick directions for moves, the shoulders for groups and the right
/// stick for scroll, as the default bindings in `input.json` give them (the run reads them from
/// the loaded data). The controller connects first, and disconnects and connects again in the
/// middle of the game, which is finished across it. It disconnects at the first card picked up
/// from a prompt's piles, which must still be picked up when it connects again. This seeded game
/// offers no prompt with piles, so it disconnects at a fixed tick instead.
#[test]
fn a_seeded_game_is_played_to_game_over_with_controller_events_only() {
    let finished = match Autoplay::new(run())
        .padding()
        .checking(Box::new(game_probe::agent::check))
        .play()
    {
        Ok(finished) => finished,
        Err(failure) => panic!("{failure}"),
    };
    let actions = &finished.actions;
    assert!(
        finished.turn > 5,
        "the game ended on turn {}",
        finished.turn
    );
    assert!(
        (actions.iter()).all(|line| line.contains(": pad ") || line.ends_with(": wait")),
        "every action is a controller event, or none while the controller is away"
    );
    assert!(
        actions[0].ends_with(": pad Connected"),
        "the controller connects first"
    );
    let gone = (actions.iter())
        .position(|line| line.contains(": pad Disconnected"))
        .expect("the controller disconnects");
    let back = gone
        + (actions[gone..].iter())
            .position(|line| line.contains(": pad Connected"))
            .expect("the controller connects again");
    let held = |line: &str| line.ends_with("with a card held");
    assert_eq!(
        held(&actions[back]),
        held(&actions[gone]),
        "a card picked up when the controller disconnected is still picked up when it connects \
         again: {} then {}",
        actions[gone],
        actions[back]
    );
    assert!(
        actions.len() > back + 20,
        "the game goes on after the reconnect"
    );
}
