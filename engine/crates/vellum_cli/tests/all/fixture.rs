use std::path::Path;
use vellum_session::ipc::FixtureMessage;
use vellum_session::protocol::PlayerView;
use vellum_session::{GameUpdate, Status};

use crate::common::TEST;
use vellum_session::protocol::Kind;

use vellum_cli::fixture::*;

#[test]
fn a_recording_stops_at_its_condition() {
    // Fixed decks: fuzz decks are drawn from every card, so a new card changes the game.
    let def: Definition = serde_json::from_value(serde_json::json!({
        "name": "t",
        "seed": 4,
        "decks": ["legacy-jeskai-control", "legacy-jeskai-control"],
        "agents": ["random", "random"],
        "until": "first target decision for seat 1",
    }))
    .unwrap();
    let messages = record_game(&TEST, &def, false).unwrap();
    let Some(FixtureMessage::Event { payload, .. }) = messages.last() else {
        panic!("a recording ends on a view");
    };
    let update: GameUpdate = serde_json::from_value(payload.clone()).unwrap();
    let Status::Deciding { decision } = update.view.status else {
        panic!("a recording stops at a decision");
    };
    assert_eq!(decision.kind, Kind::Target);
}

#[test]
fn deck_names_map_to_constructed_and_shared_decks() {
    let (format, decks) = start_decks(
        &TEST,
        &["legacy-jeskai-control".into(), "dimir-hogaak".into()],
    )
    .unwrap();
    assert_eq!(format, vellum_session::Format::CONSTRUCTED);
    assert!(!decks[0].is_empty() && !decks[1].is_empty());

    let (format, decks) = start_decks(&TEST, &["fuzz:7".into(), "fuzz:8".into()]).unwrap();
    assert_eq!(format, vellum_session::Format::CONSTRUCTED);
    assert_eq!(
        decks[0].iter().map(|(n, _)| usize::from(*n)).sum::<usize>(),
        40
    );
    assert_eq!(
        decks[1].iter().map(|(n, _)| usize::from(*n)).sum::<usize>(),
        40
    );

    let (format, decks) =
        start_decks(&TEST, &["forgetful-fish".into(), "forgetful-fish".into()]).unwrap();
    assert_eq!(format, vellum_session::Format::SHARED_DECK);
    assert_eq!(
        decks[0].iter().map(|(n, _)| usize::from(*n)).sum::<usize>(),
        80
    );
    assert!(decks[1].is_empty());

    let (format, decks) =
        start_decks(&TEST, &["shared-fuzz:7".into(), "shared-fuzz:7".into()]).unwrap();
    assert_eq!(format, vellum_session::Format::SHARED_DECK);
    assert_eq!(
        decks[0].iter().map(|(n, _)| usize::from(*n)).sum::<usize>(),
        80
    );
    assert!(decks[1].is_empty());
    // The deck is the one `shared_deck` deals for the seed.
    let expected = vellum_cards::decks::shared_deck(7, |s| TEST.fuzz_deck(s));
    let expected: Vec<(u8, String)> = expected.iter().map(|&(n, c)| (n, c.to_owned())).collect();
    assert_eq!(decks[0], expected);

    assert!(start_decks(&TEST, &["forgetful-fish".into(), "legacy-lands".into()]).is_err());
}

/// The views of `messages`, a recording.
fn views(messages: &[FixtureMessage]) -> Vec<PlayerView> {
    (messages.iter())
        .filter_map(|message| match message {
            FixtureMessage::Event { payload, .. } => Some(
                serde_json::from_value::<GameUpdate>(payload.clone())
                    .unwrap()
                    .view,
            ),
            FixtureMessage::Response { .. } => None,
        })
        .collect()
}

/// Seen from across the table, a recording is the same game to the same stop, a view of
/// each update the human was shown, from the other side and with nothing to decide: for a
/// seeded game, and for a board whose clicks play on past its stop.
#[test]
fn a_recording_from_across_the_table_shows_the_same_updates() {
    let seeded = serde_json::json!({
        "name": "t",
        "seed": 4,
        "decks": ["legacy-jeskai-control", "legacy-jeskai-control"],
        "agents": ["random", "random"],
        "until": "first target decision for seat 1",
    });
    let clicked = serde_json::json!({
        "name": "t",
        "board": "shape-pick",
        "until": "first priority decision for seat 0",
        "clicks": ["Counterspell", "Island", "press decline"],
    });
    for json in [seeded, clicked] {
        let def: Definition = serde_json::from_value(json).unwrap();
        let seats = def.seats().unwrap();
        assert_eq!(seats.len(), 2);
        let path = Path::new("unused");
        let human = views(&record_from(&TEST, &def, path, seats[0]).unwrap());
        let across = views(&record_from(&TEST, &def, path, seats[1]).unwrap());
        assert_eq!(human.len(), across.len(), "{}", def.name);
        for (mine, theirs) in human.iter().zip(&across) {
            assert_eq!(mine.turn.number, theirs.turn.number);
            assert_eq!(mine.turn.step, theirs.turn.step);
            assert_ne!(mine.turn.active, theirs.turn.active);
            assert!(!matches!(theirs.status, Status::Deciding { .. }));
        }
    }
}

/// A seeded fixture whose seats both name `forgetful-fish` records a shared-deck game, whose
/// views show the shared piles.
#[test]
fn a_fixture_of_a_shared_deck_records_a_shared_game() {
    let def: Definition = {
        serde_json::from_value(serde_json::json!({
            "name": "t",
            "seed": 4,
            "decks": ["forgetful-fish", "forgetful-fish"],
            "agents": ["random", "random"],
            "until": "first priority decision for seat 0",
        }))
        .unwrap()
    };
    let shared = record_game(&TEST, &def, false);
    let views = views(&shared.unwrap());
    assert!(!views.is_empty());
    assert!(views.iter().all(|view| view.shared.is_some()));
}

/// Each Commander pod board records its game to the first seat's precombat main phase with
/// every seat in the view, each with a life total from 18 to 40 and the combat damage some
/// commander dealt it; in the six-seat pod the last seat has left the game, and the others
/// have not.
#[test]
fn the_commander_pods_record_every_seat() {
    for (seats, turn) in [(3, 7), (4, 9), (6, 13)] {
        let def: Definition = serde_json::from_value(serde_json::json!({
            "name": format!("commander-pod-{seats}"),
            "board": format!("commander-pod-{seats}"),
            "until": format!("first priority decision for seat 0 from turn {turn}"),
            "where": ["step precombatMain"],
        }))
        .unwrap();
        assert_eq!(def.seats().unwrap().len(), 1, "a pod is seen from one seat");
        let views = views(&record_game(&TEST, &def, false).unwrap());
        let view = views.last().expect("a recording ends on a view");
        let players: Vec<_> = view.players.sides().map(|(_, player)| player).collect();
        assert_eq!(players.len(), seats);
        for player in &players {
            assert!((18..=40).contains(&player.life), "life {}", player.life);
            assert!(!player.commander_damage.is_empty());
        }
        let left = players
            .iter()
            .filter(|player| player.left.is_some())
            .count();
        assert_eq!(left, usize::from(seats == 6), "who has left the game");
    }
}
