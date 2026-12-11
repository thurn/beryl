//! A start request for a Commander game: the start screen's `format` and `opponents` seat the
//! human with their deck and one AI seat for each opponent, each playing one of the other
//! Commander decks in the order `DECKS` lists them.

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use vellum_cards::CARDS;
use vellum_protocol::{COMMANDER_FORMAT, DECKS, StartRequest};
use vellum_session::{Format, GameUpdate, Sessions, start_commander};

fn request(deck: &str, opponents: u8) -> StartRequest {
    StartRequest {
        format: Some(COMMANDER_FORMAT.to_owned()),
        opponents: Some(opponents),
        agent: "greedy".to_owned(),
        seed: Some(7),
        fair: false,
        deck: deck.to_owned(),
        opponent_deck: None,
        work: None,
    }
}

fn first_update(updates: &Receiver<GameUpdate>) -> GameUpdate {
    updates
        .recv_timeout(Duration::from_secs(120))
        .expect("the game sends a view")
}

#[test]
fn urza_with_three_opponents_seats_four_players() {
    let (send, updates) = channel();
    let sessions = Sessions::new(&CARDS, None, move |update| {
        let _ = send.send(update);
    });
    sessions
        .start(&request("commander-urza", 3))
        .expect("a Commander request starts");
    let view = first_update(&updates).view;
    assert_eq!(view.players.sides().count(), 4);
    sessions.close();
}

#[test]
fn the_ai_seats_play_the_other_commander_decks_in_order_and_start_over() {
    let game = start_commander("commander-urza", 5, "greedy", 7).unwrap();
    assert_eq!(game.format, Format::COMMANDER);
    assert_eq!(game.seats(), 6);
    let commanders: Vec<&str> = game
        .sideboards
        .iter()
        .map(|list| list[0].1.as_str())
        .collect();
    let keys: Vec<&str> = DECKS
        .iter()
        .filter(|choice| choice.format == Some(COMMANDER_FORMAT))
        .map(|choice| choice.key)
        .collect();
    let named = |key: &str| {
        vellum_card_names::decks::named(key)
            .and_then(|deck| deck.commander)
            .unwrap()
    };
    // Urza, then Adeline, Reki, Griselbrand, then around again.
    assert_eq!(
        commanders,
        [
            named("commander-urza"),
            named("commander-adeline"),
            named("commander-reki"),
            named("commander-griselbrand"),
            named("commander-adeline"),
            named("commander-reki"),
        ]
    );
    assert_eq!(keys.len(), 4);
}

#[test]
fn a_constructed_deck_is_refused_in_commander_and_a_commander_deck_outside_it() {
    let (send, _updates) = channel();
    let sessions = Sessions::new(&CARDS, None, move |update| {
        let _ = send.send(update);
    });
    assert!(sessions.start(&request("dimir-hogaak", 3)).is_err());
    let mut constructed = request("commander-urza", 1);
    constructed.format = None;
    assert!(sessions.start(&constructed).is_err());
    assert!(start_commander("commander-urza", 6, "greedy", 7).is_err());
}
