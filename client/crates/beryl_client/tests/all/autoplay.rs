//! The autoplayer (`beryl_client::autoplay`) plays whole games through the client with seeded
//! random input and fails on the first fault a check finds on any frame. A run is a function of
//! its seed, a failure names the seed and the tick, and a few seeds play to the game's end in
//! the desktop's and the phone's windows, from both seats, without the client panicking, the
//! session refusing a command or the game stalling.
//!
//! The games here are played with the interface checks off. A fault the checks find in a seed
//! is filed and fixed in its own change, with the broken state as a fixture, and the
//! autoplayer's check family runs its pinned seeds with every check; these tests cover the run
//! itself, which a fault in the first ticks would otherwise end before the game is played.

use beryl_client::autoplay::{self, Checks, FailureKind, NoVerdict, STEP, Setup, WINDOWS};
use beryl_session::Seat;
use kit_frame::frame::Frame;
use kit_probe::agent::{Context, Fault, Rule};
use kit_ui::input::Size;

fn setup(seed: u64, seat: Seat, size: Size) -> Setup {
    Setup {
        seed,
        deck: beryl_protocol::DECKS[0].key.to_owned(),
        seat,
        size,
    }
}

#[test]
fn one_seed_played_twice_takes_the_same_actions_to_the_same_end() {
    let setup = setup(4, Seat::P1, WINDOWS[0]);
    let play = || {
        autoplay::run(
            &setup,
            crate::test_data::data(),
            Checks::NONE,
            &mut NoVerdict,
        )
        .unwrap_or_else(|failure| panic!("{failure}"))
    };
    let (first, second) = (play(), play());
    assert!(
        first.turn > 2,
        "{} ended on turn {}",
        setup.command(),
        first.turn
    );
    assert!(
        first.actions == second.actions,
        "the second run of {} took other actions",
        setup.command()
    );
    assert_eq!(first.hash, second.hash, "{}", setup.command());
}

/// Finds a fault on the frame of tick 5, whose clock reads six steps.
fn fails_on_tick_5(_: &Frame, context: &Context) -> Vec<Fault> {
    if context.at != 6 * STEP {
        return Vec::new();
    }
    vec![Fault {
        rule: Rule::Overlap,
        elements: Vec::new(),
        at: context.at,
        message: "a planted fault".to_owned(),
    }]
}

#[test]
fn a_fault_on_one_frame_fails_the_run_with_its_seed_and_tick() {
    let setup = setup(3, Seat::P0, WINDOWS[1]);
    let checks = Checks {
        frame: fails_on_tick_5,
        motion: false,
    };
    let failure = autoplay::run(&setup, crate::test_data::data(), checks, &mut NoVerdict)
        .expect_err("the planted fault fails the run");
    assert_eq!(failure.tick, 5);
    assert_eq!(failure.kind, FailureKind::Check);
    assert_eq!(failure.actions.len(), 6);
    let printed = failure.to_string();
    assert!(printed.contains("seed 3"), "{printed}");
    assert!(printed.contains("tick 5"), "{printed}");
    assert!(printed.contains("a planted fault"), "{printed}");
    assert!(printed.contains(&setup.command()), "{printed}");
}

#[test]
fn three_seeds_play_to_the_end_in_both_windows_from_both_seats() {
    for (seed, seat) in [(1, Seat::P0), (2, Seat::P1), (3, Seat::P0)] {
        for size in WINDOWS {
            let setup = setup(seed, seat, size);
            let played = autoplay::run(
                &setup,
                crate::test_data::data(),
                Checks::NONE,
                &mut NoVerdict,
            )
            .unwrap_or_else(|failure| panic!("{failure}"));
            assert!(
                played.turn > 2,
                "{} ended on turn {}",
                setup.command(),
                played.turn
            );
        }
    }
}
