//! The decks a start request names for each seat: a deck of `DECKS`, the mirror when the
//! opponent's deck is not named, or a random constructed deck picked from the game's seed.

use vellum_card_names::decks;
use vellum_protocol::{DECKS, RANDOM_DECK};
use vellum_session::{Format, start_match};

/// Each seat's decklist as `StartGame` holds it, for the deck `key`.
fn list(key: &str) -> Vec<(u8, String)> {
    (decks::named(key).unwrap().list.iter())
        .map(|&(count, name)| (count, name.to_owned()))
        .collect()
}

/// The key of the constructed deck whose list is `list`.
fn key_of(list: &[(u8, String)]) -> &'static str {
    (DECKS.iter())
        .find(|choice| !choice.shared && choice.format.is_none() && self::list(choice.key) == list)
        .map(|choice| choice.key)
        .expect("a constructed deck of DECKS")
}

#[test]
fn each_seat_plays_the_deck_its_request_names() {
    let start = start_match("legacy-jeskai-control", Some("dimir-hogaak"), "greedy", 1).unwrap();
    assert_eq!(start.format, Format::CONSTRUCTED);
    assert_eq!(
        start.decks,
        [list("legacy-jeskai-control"), list("dimir-hogaak")]
    );
}

#[test]
fn no_opponent_deck_plays_the_mirror() {
    let start = start_match("dimir-hogaak", None, "greedy", 1).unwrap();
    assert_eq!(start.decks, [list("dimir-hogaak"), list("dimir-hogaak")]);
}

#[test]
fn a_shared_deck_ignores_the_opponent_deck() {
    let start = start_match("forgetful-fish", Some(RANDOM_DECK), "greedy", 1).unwrap();
    assert_eq!(start.format, Format::SHARED_DECK);
    assert_eq!(start.decks, [list("forgetful-fish"), Vec::new()]);
}

#[test]
fn the_opponent_cannot_play_a_shared_deck_alone() {
    assert!(start_match("legacy-jeskai-control", Some("forgetful-fish"), "greedy", 1).is_err());
}

#[test]
fn random_decks_are_constructed_and_replay_from_the_seed() {
    let mut seen = std::collections::BTreeSet::new();
    let mut mirrors = 0;
    for seed in 0..200 {
        let start = start_match(RANDOM_DECK, Some(RANDOM_DECK), "greedy", seed).unwrap();
        assert_eq!(start.format, Format::CONSTRUCTED);
        let again = start_match(RANDOM_DECK, Some(RANDOM_DECK), "greedy", seed).unwrap();
        assert_eq!(
            start.decks, again.decks,
            "seed {seed} picks different decks"
        );
        let (ours, theirs) = (key_of(&start.decks[0]), key_of(&start.decks[1]));
        seen.insert(ours);
        mirrors += usize::from(ours == theirs);
    }
    let constructed = DECKS
        .iter()
        .filter(|choice| !choice.shared && choice.format.is_none())
        .count();
    assert_eq!(
        seen.len(),
        constructed,
        "some deck is never picked: {seen:?}"
    );
    assert!(
        mirrors < 100,
        "the two random decks are mostly the same: {mirrors} of 200"
    );
}
