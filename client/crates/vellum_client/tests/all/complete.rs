//! The completer (`vellum_client::autoplay::Completer`) finishes a decision of each prompt shape
//! through the UI alone. Each test plays a pinned `client-autoplay` deck with seeded random
//! input until the viewer meets the first decision of one shape and purpose, hands that decision
//! to the completer, and passes when the decision has closed within `COMPLETER_ACTIONS` of the
//! completer's actions and the session has sent the next view.
//!
//! The seeds were found once by playing seeds 1 to 3 of every pinned deck from both seats and
//! listing the decisions each met. No pinned deck reaches a `Divide` prompt (damage or counters
//! divided among recipients), so no test here covers it: the completion check family, which
//! starts the client at every card spec scenario, covers it instead.

use vellum_client::autoplay::{Autoplay, COMPLETER_ACTIONS, Completed, REGULAR_WINDOW, Run, Start};
use vellum_protocol::prompt::shape_name;
use vellum_session::Seat;

/// Plays `deck` from `seed` and `seat` until the viewer's first decision whose prompt is
/// `wanted`, written `shape/purpose` as `shape_name` and `Purpose::name` write them
/// ("candidates" for a prompt the session holds no state for), and asserts that the completer
/// finishes it, giving what it finished.
fn completes(deck: &str, seed: u64, seat: Seat, wanted: &'static str, reorder: bool) -> Completed {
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
        .play()
        .unwrap_or_else(|failure| panic!("{failure}"));
    let completed = finished.completed.unwrap_or_else(|| {
        panic!(
            "`{}` ended on turn {} without meeting a {wanted} decision",
            run.command(),
            finished.turn
        )
    });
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
fn the_completer_finishes_a_candidates_prompt() {
    let _ = completes(
        "legacy-jeskai-control",
        3,
        Seat::P0,
        "candidates/mana",
        false,
    );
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
    let _ = completes("legacy-jeskai-control", 3, Seat::P0, "number/x", false);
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
