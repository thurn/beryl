//! A seeded game of the first deck (the WU Control mirror) is played to `LAST_TURN` with
//! navigation events only, as a player with a keyboard or a controller would, with every
//! generic interface check and the reachability check run on every tick. It is in this crate
//! because the live session that plays the opponent is.

use beryl_client::autoplay::{Autoplay, REGULAR_WINDOW, Run};
use beryl_session::Seat;

/// The frame checks, less two known faults, each of which a ticket under the navigation epic
/// fixes and then removes from here:
/// - the enlarged card shown for the focused hand card is drawn over the "Show log" button at
///   the top left, which the random autoplayer also finds;
/// - the buttons that choose which mana a land taps for (`Tap <land> for {W}`) are drawn over
///   table cards that stay interactive beneath them.
fn checks(
    frame: &kit_frame::frame::Frame,
    context: &kit_probe::agent::Context,
) -> Vec<kit_probe::agent::Fault> {
    let mut faults = game_probe::agent::check(frame, context);
    faults.retain(|fault| {
        let log_under_card = fault.message.contains("Show log")
            && fault.message.contains(", inspected")
            && fault.message.contains("a press goes through");
        let card_under_mana_choice = fault.message.contains("has no uncovered area")
            && fault.message.contains("under button \"Tap ");
        !(log_under_card || card_under_mana_choice)
    });
    faults
}

/// The turn the game is played to. Played to its end, the policy's game takes minutes in a test
/// build (about 20 seconds a turn pair with the checks on every tick), so the test plays to this
/// turn instead and says so: it covers the mulligan, land drops, spells, targets, mana payment
/// and priority prompts that the first turns of the deck's game offer. A game that ends sooner
/// also passes.
const LAST_TURN: u16 = 5;

#[test]
fn a_seeded_game_is_played_to_a_late_turn_with_navigation_events_only() {
    let run = Run {
        seed: 1,
        deck: beryl_protocol::DECKS[0].key.to_owned(),
        seat: Seat::P0,
        size: REGULAR_WINDOW,
    };
    match Autoplay::new(run)
        .navigating()
        .until_turn(LAST_TURN)
        .checking(Box::new(checks))
        .play()
    {
        Ok(finished) => assert!(
            finished.actions.len() > 100,
            "{} actions",
            finished.actions.len()
        ),
        Err(failure) => panic!("{failure}"),
    }
}

/// The same seeded game as `a_seeded_game_is_played_to_a_late_turn_with_navigation_events_only`,
/// with the same policy, played with controller events: south, east and north for confirm, cancel
/// and primary, d-pad and left-stick directions for moves, the shoulders for groups and the right
/// stick for scroll, as the default bindings in `input.json` give them (the run reads them from
/// the loaded data). The controller connects first, and disconnects and connects again in the
/// middle of the game, which is finished across it. The seeded game offers no prompt that lets a
/// card be picked up before turn `LAST_TURN`, so the disconnect comes at a fixed tick; the run
/// would disconnect at the first picked-up card instead, and `release_held` in `app_client` tests
/// that a picked-up card stays picked up across a disconnect.
#[test]
fn a_seeded_game_is_played_to_a_late_turn_with_controller_events_only() {
    let run = Run {
        seed: 1,
        deck: beryl_protocol::DECKS[0].key.to_owned(),
        seat: Seat::P0,
        size: REGULAR_WINDOW,
    };
    match Autoplay::new(run)
        .padding()
        .until_turn(LAST_TURN)
        .checking(Box::new(checks))
        .play()
    {
        Ok(finished) => {
            assert!(
                finished.actions.len() > 100,
                "{} actions",
                finished.actions.len()
            );
            let position = |event: &str| finished.actions.iter().position(|l| l.contains(event));
            let connected = finished
                .actions
                .iter()
                .position(|line| line.ends_with(": pad Connected"));
            assert_eq!(connected, Some(0), "the controller connects first");
            let gone = position(": pad Disconnected").expect("the controller disconnects");
            let back = finished.actions[gone..]
                .iter()
                .position(|line| line.ends_with(": pad Connected"))
                .expect("the controller connects again");
            assert!(
                finished.actions.len() > gone + back + 20,
                "the game goes on after the reconnect"
            );
        }
        Err(failure) => panic!("{failure}"),
    }
}
