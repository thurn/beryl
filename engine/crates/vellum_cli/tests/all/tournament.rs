use vellum_search::Budget;

use crate::common::TEST;
use vellum_cli::tournament::*;

/// Seats alternate and each win is credited to the agent that won it, whichever seat it
/// held: greedy beats random from both.
#[test]
fn wins_go_to_the_agent_not_the_seat() {
    let agents = ["greedy".to_owned(), "random".to_owned()];
    let r = run(
        &TEST,
        &agents,
        8,
        3,
        Budget::DEFAULT,
        false,
        false,
        None,
        None,
    )
    .unwrap();
    let p = &r.pairings[0];
    assert_eq!(
        (p.a.as_str(), p.b.as_str(), p.games),
        ("greedy", "random", 8)
    );
    assert!(p.a_wins >= 6, "{p:?}");
}

/// A paired tournament plays each seed from both seats and sorts its seeds by how the
/// first agent fared over the two.
#[test]
fn paired_games_share_a_seed_from_both_seats() {
    let agents = ["greedy".to_owned(), "random".to_owned()];
    let r = run(
        &TEST,
        &agents,
        6,
        5,
        Budget::DEFAULT,
        false,
        true,
        None,
        None,
    )
    .unwrap();
    let q = r.pairings[0].paired.expect("paired seeds");
    assert_eq!(q.a_swept + q.split + q.b_swept, 3);
    assert!(q.a_swept >= 2, "{q:?}");
    assert!(r.pairings[0].paired.is_some());
    let unpaired = run(
        &TEST,
        &agents,
        2,
        5,
        Budget::DEFAULT,
        false,
        false,
        None,
        None,
    )
    .unwrap();
    assert!(unpaired.pairings[0].paired.is_none());
}

/// `--deck` names the deck both seats play by a fixture's deck name: the Dandân deck is a game
/// of the shared-deck format, which greedy and random play to the end with the invariants
/// checked, and an unknown name is refused.
#[test]
fn a_tournament_plays_the_deck_it_names() {
    let t = vellum_cli::game::table(&TEST, "forgetful-fish").unwrap();
    assert_eq!(t.format(), vellum_engine::Format::SHARED_DECK);
    assert!(vellum_cli::game::table(&TEST, "no-such-deck").is_err());
    let agents = ["greedy".to_owned(), "random".to_owned()];
    let r = run(
        &TEST,
        &agents,
        2,
        1,
        Budget::DEFAULT,
        true,
        false,
        None,
        Some("forgetful-fish"),
    )
    .unwrap();
    let p = &r.pairings[0];
    assert_eq!(p.a_wins + p.b_wins + p.draws, 2, "{p:?}");
}

/// With no deck named, game `seed` of a command plays a pairing of the test decks the `Small`
/// layout holds, walking every ordered pair of them as the seed increases, and says which
/// decks those are; a named deck is played in both seats.
#[test]
fn a_game_with_no_deck_plays_the_test_pairing_of_its_seed() {
    use vellum_cards::decks::{TEST_DECKS, named};
    use vellum_cli::game::{game_table, playable_test_decks};
    let playable = playable_test_decks(&TEST);
    assert!(playable.len() >= 2, "{playable:?}");
    assert!(playable.iter().all(|k| TEST_DECKS.contains(k)));
    let len = playable.len() as u64;
    let mut seen = Vec::new();
    for seed in 0..len * len {
        let (keys, t) = game_table(&TEST, None, seed).unwrap();
        assert!(!seen.contains(&keys), "seed {seed} repeats {keys:?}");
        assert_eq!(t.format(), vellum_engine::Format::CONSTRUCTED);
        for key in &keys {
            for (_, name) in named(key).unwrap().list {
                assert!(
                    t.index_named::<vellum_engine::CardIx>(name).is_some(),
                    "{name}"
                );
            }
        }
        seen.push(keys);
    }
    assert_eq!(game_table(&TEST, None, len * len).unwrap().0, seen[0]);
    let (keys, _) = game_table(&TEST, Some("legacy-lands"), 7).unwrap();
    assert_eq!(keys, ["legacy-lands", "legacy-lands"]);
}
