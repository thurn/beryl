//! The autoplayer (`beryl_client::autoplay`) repeats a run exactly from its seed, plays seeded
//! games in the desktop and phone windows until they end or a frame check finds a fault, and
//! fails a run at the tick a check finds a fault, naming the seed and the tick.

use beryl_client::autoplay::{Autoplay, COMPACT_WINDOW, Failure, REGULAR_WINDOW, Run, Why};
use beryl_session::Seat;
use kit_probe::agent::{Fault, Rule};
use kit_ui::input::Size;

fn run(seed: u64, seat: Seat, size: Size) -> Run {
    Run {
        seed,
        deck: beryl_protocol::DECKS[0].key.to_owned(),
        seat,
        size,
    }
}

/// What a run did: every action, the game's final position, and how it failed, if it did.
fn outcome(run: &Run) -> (Vec<String>, u64, Option<(u32, Why)>) {
    match Autoplay::new(run.clone()).play() {
        Ok(finished) => (finished.actions, finished.hash, None),
        Err(failure) => (
            failure.actions,
            failure.hash,
            Some((failure.tick, failure.why)),
        ),
    }
}

#[test]
fn one_seed_played_twice_takes_the_same_actions_to_the_same_end() {
    let run = run(11, Seat::P0, REGULAR_WINDOW);
    let (actions, hash, failed) = outcome(&run);
    assert!(
        actions.len() > 100,
        "`{}` ended after {} actions: {failed:?}",
        run.command(),
        actions.len()
    );
    let again = outcome(&run);
    assert!(
        actions == again.0,
        "the second run of `{}` took other actions",
        run.command()
    );
    assert_eq!(hash, again.1, "`{}`", run.command());
    assert_eq!(failed, again.2, "`{}`", run.command());
}

/// Each run plays in both windows and from both seats until the game ends or a frame check
/// finds a fault: the session never refuses what the client sent, and no game stalls.
#[test]
fn seeded_runs_play_in_the_regular_and_compact_windows() {
    for (seed, seat) in [(1, Seat::P0), (2, Seat::P1), (3, Seat::P0)] {
        for size in [REGULAR_WINDOW, COMPACT_WINDOW] {
            let run = run(seed, seat, size);
            if let Err(failure) = Autoplay::new(run.clone()).play() {
                assert!(
                    matches!(failure.why, Why::Faults(_)) && failure.tick > 0,
                    "{failure}"
                );
            }
        }
    }
}

#[test]
fn a_fault_on_the_fifth_tick_fails_the_run_with_its_seed_and_tick() {
    let run = run(4, Seat::P0, REGULAR_WINDOW);
    let mut checked = 0;
    let failure: Box<Failure> = Autoplay::new(run.clone())
        .checking(Box::new(move |_, context| {
            checked += 1;
            if checked < 6 {
                return Vec::new();
            }
            vec![Fault {
                rule: Rule::Overlap,
                elements: Vec::new(),
                at: context.at,
                message: "a planted fault".to_owned(),
            }]
        }))
        .play()
        .expect_err("the planted fault fails the run");
    assert_eq!(failure.tick, 5);
    assert!(matches!(&failure.why, Why::Faults(faults) if faults.len() == 1));
    let printed = failure.to_string();
    assert!(printed.contains("seed 4"), "{printed}");
    assert!(printed.contains("tick 5"), "{printed}");
    assert!(printed.contains(&run.command()), "{printed}");
}
