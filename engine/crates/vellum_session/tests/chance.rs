//! Saves record what chance produced (`vellum_engine::chance`): each hidden card as a player
//! first learns it and each coin flip. A save replays the same under another seed, so it does
//! not depend on the seed, and a record chance cannot reproduce stops the replay.

use crate::common::{before_v16, english};
use std::collections::BTreeSet;
use std::sync::LazyLock;
use vellum_session::protocol::Side;

use vellum_card::effect::build::{discard_at_random, target_player};
use vellum_card::{Ability, Amount, CardDef, Face, TargetSpec, Types};
use vellum_cards::CARDS;
use vellum_cards::decks::test_pairing;
use vellum_cards::names;
use vellum_engine::{CardTable, Decklist, GameTable};
use vellum_session::checkpoint::Checkpoint;
use vellum_session::migrate;
use vellum_session::protocol::{Candidate, GameEvent, Why, ZoneName};
use vellum_session::replay::{Entry, FORMAT_VERSION};
use vellum_session::save::{Act, Described};
use vellum_session::{
    CandidateIndex, Game, PlayerView, ReplayFile, Seat, SessionError, SessionId, StartGame, Status,
    StopsSetting,
};

const SESSION: SessionId = SessionId(1);

/// The most decisions of a game played here.
const DECISIONS: usize = 600;

fn owned(deck: &Decklist) -> Vec<(u8, String)> {
    deck.iter().map(|&(n, name)| (n, name.to_owned())).collect()
}

/// Plays a game between `decks` from `seed` to its end, or for [`DECISIONS`] of the human's
/// decisions: the random agent in both seats, answering for the human as a stand-in.
fn played(seed: u64, decks: [&Decklist; 2]) -> (Game, PlayerView) {
    let start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed,
        decks: (decks.map(owned)).into(),
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::EXACT,
        sideboards: Vec::new(),
    };
    let mut game = Game::new(&CARDS, &start, SESSION).unwrap();
    game.set_stand_in("random").unwrap();
    let mut last = None;
    for _ in 0..DECISIONS {
        while let Some(view) = game.next_view() {
            last = Some(view);
        }
        if matches!(last.as_ref().unwrap().status, Status::Over { .. }) {
            break;
        }
        game.answer_by_stand_in();
    }
    while let Some(view) = game.next_view() {
        last = Some(view);
    }
    (game, last.unwrap())
}

/// The log of a save as a later replay must reproduce it: each answer by what it does (its
/// index depends on where the game's cards happen to lie), each other entry but checkpoints
/// whole ([`same_boards`] compares those).
fn meaning(file: &ReplayFile) -> Vec<Result<Option<Described>, Box<Entry>>> {
    file.log
        .iter()
        .filter(|e| !matches!(e, Entry::Checkpoint(_)))
        .map(|e| match e {
            Entry::Choice(c) | Entry::Auto(c) => Ok(c.what.clone()),
            e => Err(Box::new(e.clone())),
        })
        .collect()
}

/// Asserts that `a` and `b` record the same board as each turn begins, as a replay checks.
fn same_boards(t: &GameTable, a: &ReplayFile, b: &ReplayFile) {
    let boards = |f: &ReplayFile| -> Vec<Checkpoint> {
        f.log
            .iter()
            .filter_map(|e| match e {
                Entry::Checkpoint(c) => Some((**c).clone()),
                _ => None,
            })
            .collect()
    };
    let (a, b) = (boards(a), boards(b));
    assert_eq!(a.len(), b.len());
    assert!(!a.is_empty());
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a.difference(t, b), None, "turn {}", a.turn);
    }
}

/// What the human sees of the game, by name rather than by slot: the turn, the life totals,
/// and each object they see.
fn seen(view: &PlayerView) -> (String, [i64; 2], Vec<String>) {
    let mut objects: Vec<String> = view
        .objects
        .iter()
        .map(|o| {
            format!(
                "{:?} {:?} {:?} {:?} tapped {} damage {}",
                o.zone, o.owner, o.controller, o.name, o.tapped, o.damage
            )
        })
        .collect();
    objects.sort();
    (
        format!("{:?}", view.turn),
        [
            view.players.you().life,
            view.players.at(Side::OPPONENT).life,
        ],
        objects,
    )
}

/// `file` replayed under another seed: the same log, and the human sees the same.
fn replays_under_another_seed(file: &ReplayFile, view: &PlayerView) {
    let mut other = file.clone();
    other.seed ^= 0x5eed_0000_0000;
    let (again, replayed) = Game::from_replay(&CARDS, &other, SESSION).unwrap();
    assert_eq!(meaning(again.replay()), meaning(file), "seed {}", file.seed);
    same_boards(again.table(), again.replay(), file);
    assert_eq!(again.replay().chooser, file.chooser);
    assert_eq!(seen(&replayed), seen(view), "seed {}", file.seed);
}

/// A deck of the cards whose chance events these tests look for, with lands to cast them: a
/// coin flip (Mana Crypt), a shuffle and draw seven (Timetwister), a look at a hand (Elite
/// Spellbinder), at a library's top (Stock Up) and Brainstorm (Jace, the Mind Sculptor). The
/// constructed test decks play only some of these, so a game of them alone would not show each.
const CHANCE_DECK: &Decklist = &[
    (12, names::ISLAND),
    (8, names::PLAINS),
    (4, names::MANA_CRYPT),
    (4, names::TIMETWISTER),
    (4, names::ELITE_SPELLBINDER),
    (4, names::STOCK_UP),
    (4, names::JACE_THE_MIND_SCULPTOR),
];

/// The kinds of random event a game's log shows, among those these tests look for.
fn events(file: &ReplayFile) -> BTreeSet<&'static str> {
    let mut kinds = BTreeSet::new();
    let mut burst = (0, 0);
    for entry in &file.log {
        match entry {
            Entry::Flip { .. } => {
                kinds.insert("coin flip");
            }
            Entry::Reveal { player, .. } => {
                burst = if burst.0 == *player + 1 {
                    (burst.0, burst.1 + 1)
                } else {
                    (*player + 1, 1)
                };
                // A library searched shows its owner every card in it at once.
                if burst.1 == 20 {
                    kinds.insert("library search");
                }
            }
            Entry::Choice(c) | Entry::Auto(c) => {
                burst = (0, 0);
                let Some(what) = &c.what else { continue };
                match &what.act {
                    Act::Mulligan => {
                        kinds.insert("mulligan");
                    }
                    Act::Cast { card, .. } if card.name == "Timetwister" => {
                        kinds.insert("shuffle and draw seven");
                    }
                    Act::Cast { card, .. } if card.name == "Elite Spellbinder" => {
                        kinds.insert("look at a hand");
                    }
                    Act::Cast { card, .. } if card.name == "Stock Up" => {
                        kinds.insert("look at a library's top");
                    }
                    // Its second loyalty ability is Brainstorm's.
                    Act::Activate { card, ability }
                        if card.name == "Jace, the Mind Sculptor" && ability.n == 1 =>
                    {
                        kinds.insert("brainstorm");
                    }
                    _ => {}
                }
            }
            _ => burst = (0, 0),
        }
    }
    kinds
}

#[test]
fn a_save_records_each_card_as_it_is_first_seen_and_the_flip_winner() {
    let (game, _) = played(1, test_pairing(1).map(|d| d.list));
    let file = game.replay();
    assert_eq!(file.format_version, FORMAT_VERSION);
    let first_seen: Vec<&Entry> = file
        .log
        .iter()
        .filter(|e| matches!(e, Entry::Reveal { .. }))
        .collect();
    // Both opening hands at least.
    assert!(first_seen.len() >= 14, "{first_seen:?}");
    assert!(file.chooser.is_some());
    let json = serde_json::to_string(file).unwrap();
    assert_eq!(&serde_json::from_str::<ReplayFile>(&json).unwrap(), file);
}

/// Games of the decks that shuffle, search, look at hands and libraries, mulligan and flip
/// coins each replay the same under another seed: their records alone deal every card seen.
#[test]
fn a_save_replays_the_same_under_another_seed() {
    let mut kinds = BTreeSet::new();
    // Two games that between them show every kind of chance event below: seed 5 of the chance
    // deck shows all but a library search, which a game of the test decks' seed 0 shows. Seeds
    // 0 to 11 of the old sweep cost 9 s of every fast check.
    let games = [(5, [CHANCE_DECK; 2]), (0, test_pairing(0).map(|d| d.list))];
    for (seed, decks) in games {
        let (game, view) = played(seed, decks);
        replays_under_another_seed(game.replay(), &view);
        kinds.extend(events(game.replay()));
    }
    let wanted = BTreeSet::from([
        "brainstorm",
        "coin flip",
        "library search",
        "look at a hand",
        "look at a library's top",
        "mulligan",
        "shuffle and draw seven",
    ]);
    assert_eq!(kinds, wanted);
}

/// Games of the earlier test decks (the WU decks, since removed) where a replay under another seed once parted from the
/// record, each at a tie broken by slot (these seeds now deal other games), which the deal and shuffles choose at random: an effect named by its source's slot,
/// combat damage left over after a division, copies of a card one player controls but
/// different players own, and a copy in hand the other player knows taken for one they don't.
#[test]
fn games_that_found_slot_order_ties_replay_the_same_under_another_seed() {
    for seed in [17, 19, 48, 55, 65, 72] {
        let (game, view) = played(seed, test_pairing(seed).map(|d| d.list));
        replays_under_another_seed(game.replay(), &view);
    }
}

/// [`games_that_found_slot_order_ties_replay_the_same_under_another_seed`] over more seeds,
/// too slow for every check: run it after a change to how candidates are told apart.
#[test]
#[ignore = "a sweep of 68 games, about 12 s in a debug build"]
fn a_wider_sweep_replays_the_same_under_another_seed() {
    let parted: Vec<u64> = (12..80)
        .filter(|&seed| {
            std::panic::catch_unwind(|| {
                let (game, view) = played(seed, test_pairing(seed).map(|d| d.list));
                replays_under_another_seed(game.replay(), &view);
            })
            .is_err()
        })
        .collect();
    assert!(parted.is_empty(), "seeds whose replays parted: {parted:?}");
}

#[test]
fn a_recorded_card_no_unseen_card_can_be_stops_the_replay() {
    // A card of which the deck has one, seen first, then recorded as seen again in its
    // owner's next card first seen: the one copy is known by then. The pair is in the opening
    // hands, before the first checkpoint: a game replays past a later bad record by rebuilding
    // from its turn's checkpoint, so only an opening one stops it. The first game of the
    // seeds that deals such a pair is used.
    let (mut file, once, again) = (0..16)
        .find_map(|seed| {
            let decks = test_pairing(seed).map(|d| d.list);
            let (game, _) = played(seed, decks);
            let file = game.replay().clone();
            let opening = (file.log.iter())
                .position(|e| matches!(e, Entry::Checkpoint(_)))
                .unwrap_or(file.log.len());
            let reveals: Vec<usize> = (0..opening)
                .filter(|&i| matches!(file.log[i], Entry::Reveal { .. }))
                .collect();
            let (once, again) = reveals
                .windows(2)
                .map(|w| (w[0], w[1]))
                .find(|&(a, b)| match (&file.log[a], &file.log[b]) {
                    (
                        Entry::Reveal { player, card },
                        Entry::Reveal {
                            player: next,
                            card: other,
                        },
                    ) => {
                        let single = decks[usize::from(*player)]
                            .iter()
                            .any(|&(n, name)| n == 1 && name == card);
                        player == next && card != other && single
                    }
                    _ => false,
                })?;
            Some((file, once, again))
        })
        .expect("a game among the first seeds deals a single card, then another of its owner's");
    let Entry::Reveal { card, .. } = file.log[once].clone() else {
        unreachable!("a reveal")
    };
    let Entry::Reveal { card: twin, .. } = &mut file.log[again] else {
        unreachable!("a reveal")
    };
    *twin = card.clone();
    let err = match Game::from_replay(&CARDS, &file, SESSION) {
        Err(SessionError::BadReplay { reason }) => english(&reason),
        other => panic!("replayed: {:?}", other.map(|_| ())),
    };
    assert!(
        err.contains(&card) && err.contains("no card of theirs that no player knows"),
        "{err}"
    );
}

#[test]
fn a_recorded_reveal_that_never_happens_stops_the_replay() {
    let decks = test_pairing(3).map(|d| d.list);
    let (game, _) = played(3, decks);
    let mut file = game.replay().clone();
    // After the opening hands, before the answer that follows them.
    let at = file
        .log
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Entry::Choice(_)))
        .nth(1)
        .unwrap()
        .0;
    file.log.insert(
        at,
        Entry::Reveal {
            player: 0,
            card: decks[0].last().unwrap().1.to_owned(),
        },
    );
    let err = match Game::from_replay(&CARDS, &file, SESSION) {
        Err(SessionError::BadReplay { reason }) => english(&reason),
        other => panic!("replayed: {:?}", other.map(|_| ())),
    };
    assert!(err.contains("never happened"), "{err}");
}

#[test]
fn a_version_2_save_upgrades_to_version_3_from_its_seed() {
    let (game, view) = played(4, test_pairing(4).map(|d| d.list));
    let mut old = game.replay().clone();
    old.format_version = 2;
    old.chooser = None;
    old.log.retain(|e| {
        !matches!(
            e,
            Entry::Reveal { .. } | Entry::Flip { .. } | Entry::Checkpoint(_)
        )
    });
    let (_, replayed) = Game::from_replay(&CARDS, &old, SESSION).unwrap();
    assert_eq!(replayed, view);
    let v3 = migrate::CHAIN[1](serde_json::to_value(&old).unwrap(), &CARDS).unwrap();
    let v3: ReplayFile = serde_json::from_value(v3).unwrap();
    assert_eq!(v3.format_version, 3);
    // With the outcomes its seed produced, and no checkpoints, which version 3 lacks.
    assert_eq!(v3.chooser, game.replay().chooser);
    assert!(!v3.log.iter().any(|e| matches!(e, Entry::Checkpoint(_))));
    assert_eq!(meaning(&v3), meaning(game.replay()));
    let (again, replayed) = Game::from_replay(&CARDS, &v3, SESSION).unwrap();
    assert_eq!(replayed, view);
    assert_eq!(again.replay().format_version, FORMAT_VERSION);
}

/// A version 4 save names no object's owner nor whether the other player knows it: replay
/// takes an object either way, so it still plays on a build that tells them apart.
#[test]
fn a_version_4_save_replays_without_owners_or_cards_shown() {
    let (game, view) = played(65, test_pairing(65).map(|d| d.list));
    let mut old = serde_json::to_value(game.replay()).unwrap();
    old["formatVersion"] = 4.into();
    let mut stripped = 0;
    strip(&mut old["log"], &mut stripped);
    assert!(stripped > 0, "no object named its owner or was shown");
    let v5 = migrate::to_current(old, &CARDS).unwrap();
    assert_eq!(v5.format_version, FORMAT_VERSION);
    let (_, replayed) = Game::from_replay(&CARDS, &v5, SESSION).unwrap();
    assert_eq!(replayed, before_v16(view));
}

/// Removes each object's `owner` and `shown` under `value`, counting them in `n`.
fn strip(value: &mut serde_json::Value, n: &mut usize) {
    match value {
        serde_json::Value::Object(fields) => {
            if fields.contains_key("zone") && fields.contains_key("controller") {
                for key in ["owner", "shown"] {
                    *n += usize::from(fields.remove(key).is_some());
                }
            }
            fields.values_mut().for_each(|v| strip(v, n));
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| strip(v, n)),
        _ => {}
    }
}

/// Haunted Fengraf picks a creature card at random from its controller's graveyard: the save
/// records which card was picked (`Entry::Pick`), so replaying under other seeds returns the
/// exact same card to hand.
#[test]
fn a_random_pick_replays_to_the_same_card_under_another_seed() {
    let fengraf_deck: &Decklist = &[
        (10, "Haunted Fengraf"),
        (20, "Island"),
        (15, "Wetland Sambar"),
        (15, "Geist of the Moors"),
    ];
    let opponent_deck: &Decklist = &[(30, "Island"), (30, "Wetland Sambar")];
    let (game, view) = (1u64..=20)
        .map(|seed| played(seed, [fengraf_deck, opponent_deck]))
        .find(|(g, _)| {
            g.replay()
                .log
                .iter()
                .any(|e| matches!(e, Entry::Pick { .. }))
        })
        .expect("a game with Haunted Fengraf should record an Entry::Pick");
    let file = game.replay();
    for mask in [0x5eed_0000_0000u64, 0x1234_5678, 0xdead_beef] {
        let mut other = file.clone();
        other.seed ^= mask;
        let (again, replayed) = Game::from_replay(&CARDS, &other, SESSION).unwrap();
        assert_eq!(meaning(again.replay()), meaning(file));
        same_boards(again.table(), again.replay(), file);
        assert_eq!(again.replay().chooser, file.chooser);
        assert_eq!(seen(&replayed), seen(&view));
    }
}

static RANDOM_DISCARD: CardDef = vellum_card::definition::card(
    "Test Random Discard",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::opponent())
            .effect(&discard_at_random(target_player(), Amount::Fixed(2)))])],
);

#[test]
fn random_discard_flights_follow_the_pick_order_and_replay_from_a_save() {
    static TEST_CARDS: &[&CardDef] = &[&RANDOM_DISCARD];
    static CARDS_WITH_DISCARD: LazyLock<CardTable> =
        LazyLock::new(|| CardTable::overriding(&CARDS, TEST_CARDS));
    let start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed: 9,
        decks: vec![
            owned(&[(60, RANDOM_DISCARD.name)]),
            owned(&[(30, "Island"), (30, "Plains")]),
        ],
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::EXACT,
        sideboards: Vec::new(),
    };
    let mut game = Game::new(&CARDS_WITH_DISCARD, &start, SESSION).unwrap();
    let view = (0..160)
        .find_map(|_| {
            let view = game.next_view().expect("another view before the discard");
            if view.events.iter().any(|event| {
                matches!(
                    event,
                    GameEvent::ZoneChange {
                        reason: Why::RandomDiscard,
                        ..
                    }
                )
            }) {
                return Some(view);
            }
            if let Status::Deciding { decision } = &view.status {
                let index = decision
                    .candidates
                    .iter()
                    .position(|candidate| {
                        matches!(
                            candidate.option,
                            Candidate::Cast { .. } | Candidate::Keep | Candidate::Play
                        )
                    })
                    .unwrap_or(0);
                let answer = game
                    .open()
                    .unwrap()
                    .answer(decision.id, CandidateIndex(index.try_into().unwrap()))
                    .unwrap();
                game.choose(answer);
            }
            None
        })
        .expect("the seeded game reaches random discard");

    assert_random_discard_flights(&view, game.replay());

    let mut file: ReplayFile =
        serde_json::from_slice(&serde_json::to_vec(game.replay()).unwrap()).unwrap();
    for seed in [start.seed, start.seed ^ 0x5eed_0000_0000] {
        file.seed = seed;
        let (again, replayed) = Game::from_replay(&CARDS_WITH_DISCARD, &file, SESSION).unwrap();
        assert_eq!(meaning(again.replay()), meaning(&file));
        assert_eq!(seen(&replayed), seen(&view));
    }
}

fn assert_random_discard_flights(view: &PlayerView, replay: &ReplayFile) {
    let slots: Vec<_> = view
        .events
        .iter()
        .filter_map(|event| match event {
            GameEvent::ZoneChange {
                slot,
                from: ZoneName::Hand,
                to: ZoneName::Graveyard,
                reason: Why::RandomDiscard,
                ..
            } => Some(*slot),
            _ => None,
        })
        .collect();
    assert_eq!(slots.len(), 2);
    let script = view.script.as_ref().unwrap();
    let (flown, names): (Vec<_>, Vec<_>) = script
        .beats
        .iter()
        .flatten()
        .filter_map(|step| match &step.act {
            vellum_session::script::Act::Fly {
                from: ZoneName::Hand,
                why: Why::RandomDiscard,
                object,
                ..
            } => Some((object.slot, object.name.as_deref().unwrap())),
            _ => None,
        })
        .unzip();
    assert_eq!(flown, slots);
    let timings: Vec<_> = script
        .beats
        .iter()
        .flatten()
        .zip(&script.timing)
        .filter_map(|(step, timing)| {
            matches!(
                step.act,
                vellum_session::script::Act::Fly {
                    why: Why::RandomDiscard,
                    ..
                }
            )
            .then_some((timing.case.as_deref(), timing.stagger))
        })
        .collect();
    assert_eq!(timings, vec![(Some("opponent random discard"), 300.0); 2]);
    let picks: Vec<_> = replay
        .log
        .iter()
        .filter_map(|entry| match entry {
            Entry::Pick { player: 1, card } => Some(card.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(names, picks);
}
