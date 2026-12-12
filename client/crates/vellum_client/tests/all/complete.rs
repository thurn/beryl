//! The completer (`vellum_client::autoplay::Completer`) finishes a decision of each prompt shape
//! through the UI alone. Each test plays a pinned `client-autoplay` deck with seeded random
//! input until the viewer meets the first decision of one shape and purpose, hands that decision
//! to the completer, and passes when the decision has closed within `COMPLETER_ACTIONS` of the
//! completer's actions and the session has sent the next view.
//!
//! Each test names a deck and seat whose games meet the decision, and plays seeds from the one it
//! names upward until a game does, up to `SEEDS` games. A change to the interface changes which
//! random actions a seed takes, so a single pinned seed stops meeting its decision whenever the
//! screen changes; the first seed is still the one found by playing seeds 1 to 3 of every pinned
//! deck from both seats and listing the decisions each met. No pinned deck reaches a `Divide` prompt (damage or counters
//! divided among recipients), so no test here covers it: the completion check family, which
//! starts the client at every card spec scenario, covers it instead.

use vellum_client::autoplay::{
    Autoplay, COMPLETER_ACTIONS, Completed, Finished, REGULAR_WINDOW, Run, Start,
};
use vellum_protocol::prompt::shape_name;
use vellum_session::Seat;

/// How many seeds, from the one a test names, `completes` plays before it gives up on meeting the
/// decision.
const SEEDS: u64 = 8;

/// Plays `deck` from `seat` with seeds from `first` upward until a game meets a decision of the
/// viewer's whose prompt is `wanted`, written `shape/purpose` as `shape_name` and `Purpose::name`
/// write them ("candidates" for a prompt the session holds no state for), and asserts that the
/// completer finishes it, giving what it finished.
fn completes(deck: &str, first: u64, seat: Seat, wanted: &'static str, reorder: bool) -> Completed {
    let mut ended = Vec::new();
    for seed in first..first + SEEDS {
        let run = Run {
            seed,
            start: Start::Deck {
                deck: deck.to_owned(),
            },
            seat,
            size: REGULAR_WINDOW,
        };
        let finished = Autoplay::new(run.clone())
            .completing(Box::new(move |decision| {
                let shape = decision
                    .prompt
                    .body
                    .shape()
                    .map_or("candidates", shape_name);
                let key = format!("{shape}/{}", decision.prompt.purpose.name());
                (key == wanted).then_some(reorder)
            }))
            .play();
        // A game that fails before it meets the decision, such as at another decision's soft
        // lock, is the `client-autoplay` checks' to catch, so the search goes on to the next seed.
        match finished {
            Ok(Finished {
                completed: Some(completed),
                ..
            }) => return checked(&run, wanted, completed),
            Ok(finished) => ended.push(format!("`{}` (turn {})", run.command(), finished.turn)),
            Err(failure) => ended.push(format!("`{}` ({failure})", run.command())),
        }
    }
    panic!("no game met a {wanted} decision: {}", ended.join(", "))
}

/// Asserts that the decision `run` handed to the completer is the `wanted` one and that the
/// completer closed it within `COMPLETER_ACTIONS`.
fn checked(run: &Run, wanted: &str, completed: Completed) -> Completed {
    assert!(
        completed.decision.contains(&format!("({wanted})")),
        "`{}` completed {}",
        run.command(),
        completed.decision
    );
    assert!(
        completed.actions <= COMPLETER_ACTIONS,
        "`{}`: {completed:?}",
        run.command()
    );
    completed
}

#[test]
fn the_completer_finishes_a_priority_pick() {
    let _ = completes("forgetful-fish", 1, Seat::P0, "pick/priority", false);
}

#[test]
fn the_completer_finishes_a_target_pick() {
    let _ = completes("legacy-deadguy-ale", 1, Seat::P1, "pick/target", false);
}

#[test]
fn the_completer_finishes_a_mode() {
    let _ = completes("forgetful-fish", 1, Seat::P1, "mode/act", false);
}

#[test]
fn the_completer_finishes_a_split() {
    let _ = completes("forgetful-fish", 1, Seat::P0, "split/put-back", false);
}

#[test]
fn the_completer_finishes_a_yes_or_no_question() {
    let _ = completes("legacy-doomsday", 2, Seat::P1, "yesNo/may-shuffle", false);
}

#[test]
fn the_completer_finishes_a_number() {
    let _ = completes("legacy-jeskai-control", 24, Seat::P0, "number/x", false);
}

#[test]
fn the_completer_finishes_a_payment() {
    let _ = completes("forgetful-fish", 1, Seat::P0, "pay/mana", false);
}

#[test]
fn the_completer_finishes_a_declaration() {
    let _ = completes(
        "legacy-badgermole-elves",
        1,
        Seat::P0,
        "declare/attack",
        false,
    );
}

#[test]
fn the_completer_finishes_an_order() {
    let _ = completes(
        "legacy-deadguy-ale",
        1,
        Seat::P0,
        "order/trigger-order",
        false,
    );
}

#[test]
fn the_completer_finishes_an_order_after_reordering_it() {
    let completed = completes(
        "legacy-deadguy-ale",
        1,
        Seat::P0,
        "order/trigger-order",
        true,
    );
    // The drag of the first trigger onto the last, and then Done.
    assert!(completed.actions >= 2, "{completed:?}");
}

#[test]
fn the_completer_finishes_a_catalog() {
    let _ = completes("forgetful-fish", 2, Seat::P1, "catalog/replace-word", false);
}
