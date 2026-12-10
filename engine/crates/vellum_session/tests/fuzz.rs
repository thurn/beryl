//! Session games that shrink: whole games
//! played through a [`Game`], each update drawn for both seats with its script, in a build with
//! debug assertions on, so that every script is held to the replay check and the rule
//! invariants where it is built (`script/build.rs`). `VELLUM_FUZZ_GAMES=<n>` plays more games,
//! as `just fuzz` does, and `VELLUM_FUZZ_FIRST_SEED=<n>` plays ones no run from another seed
//! played.
//!
//! A game is a seed, which deals two fuzz decks, picks the human's seat and stops and draws the
//! game's randomness, and the choices taken at its decisions in the order the engine asks them
//! of either seat, each an index taken modulo the decision's candidate count: the human answers
//! through the session as a client does, the other seat is an agent reading the same list. It
//! plays until its choices run out or it ends. proptest generates the choices and, when a game
//! panics, shrinks them to the fewest that still do, as `vellum_search`'s `tests/shrink.rs` does
//! for engine games; the test prints the seed, the choices and the panic, which names the
//! script that broke a check and holds its text.

use std::hash::{DefaultHasher, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngAlgorithm, TestError, TestRng, TestRunner};
use vellum_cards::CARDS;
use vellum_cards::decks::{
    FORGETFUL_FISH, fuzz_deck, fuzz_deck_from, keystone_family, pool_deck, shared_deck,
};
use vellum_engine::{
    Choice, Decision, Format, GameTable, Layout, Observation, Profile, SameState, Seat, State,
};
use vellum_protocol::protocol::{OutcomeView, Stall};
use vellum_search::{Agent, AgentDecision};

use vellum_session::{
    CandidateIndex, DecisionId, Game, PlayerView, Prepared, SessionId, Status, StopsSetting,
};

/// The most choices a game is generated with: past most random games' ends.
const MOST_CHOICES: usize = 600;

/// The most decisions a session fuzz game may take before failing as stuck in a loop.
const MOST_DECISIONS: usize = 20_000;

/// A fuzz game: its seed, the cards its decks are dealt from, and the choice at each decision,
/// by index modulo the candidates.
#[derive(Clone, Debug)]
struct Fuzz {
    seed: u64,
    deck: Deck,
    /// Whether both players share one library and graveyard dealt from the first deck
    /// (`Format::SHARED_DECK`).
    shared: bool,
    choices: Vec<u16>,
}

/// The fuzz deck a seed deals: from every implemented card, or from a few keystone families.
type Deck = fn(u64) -> Vec<(u8, &'static str)>;

/// A fuzz deck of the `turn` and `subgames` keystone families' cards with the basic lands: an
/// additional upkeep or combat, a skipped or ended turn, an extra turn, a restart and a
/// subgame, each in every deck.
fn turn_and_game_deck(seed: u64) -> Vec<(u8, &'static str)> {
    let mut cards = keystone_family("turn").expect("the turn family");
    for card in keystone_family("subgames").expect("the subgames family") {
        if !cards.iter().any(|c| c.name == card.name) {
            cards.push(card);
        }
    }
    fuzz_deck_from(seed, &cards)
}

/// A fuzz deck of one keystone family of card shapes and face-down cards, the family chosen by
/// the seed: split cards and fuse, Adventures, prepared and modal double-faced cards, a
/// prototype, transforming, flipping and melding permanents, a Saga, a Class, a Case, a leveler
/// and morph, each family's cards in every deck of it.
fn card_shape_deck(seed: u64) -> Vec<(u8, &'static str)> {
    const FAMILIES: &[&str] = &[
        "split",
        "casting",
        "turn-in-place",
        "meld",
        "sagas",
        "designations",
        "face-down",
    ];
    // The second deck of a game is dealt from the seed plus 2^32 (`Fuzz::session`), so the
    // family comes from the low 32 bits, which both decks share.
    let family = FAMILIES[(seed & 0xFFFF_FFFF) as usize % FAMILIES.len()];
    fuzz_deck_from(seed, &keystone_family(family).expect("a keystone family"))
}

/// A fuzz deck of the `casting` and `combat` keystone families' cards with the basic lands:
/// cascade, casting while searching a library, hand-only cast triggers, multi-blocking,
/// double strike, banding and "bands with other".
fn casting_and_combat_deck(seed: u64) -> Vec<(u8, &'static str)> {
    let mut cards = keystone_family("casting").expect("the casting family");
    for card in keystone_family("combat").expect("the combat family") {
        if !cards.iter().any(|c| c.name == card.name) {
            cards.push(card);
        }
    }
    fuzz_deck_from(seed, &cards)
}

/// The choices of a game as both seats take them, shared by the agent in the other seat and
/// the loop answering the human: the choices to take, and the indices taken so far.
#[derive(Clone, Default)]
struct Picks(Arc<Mutex<(Vec<u16>, Vec<u16>)>>);

impl Picks {
    /// The next choice at a decision of `n` candidates, as an index, or None once the
    /// choices have run out.
    fn take(&self, n: usize) -> Option<u16> {
        let mut picks = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (choices, taken) = &mut *picks;
        let &choice = choices.get(taken.len())?;
        let index = u16::try_from(usize::from(choice) % n).expect("a candidate index");
        taken.push(index);
        Some(index)
    }

    fn exhausted(&self) -> bool {
        let picks = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        picks.1.len() >= picks.0.len()
    }

    fn taken(&self) -> Vec<u16> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .clone()
    }
}

impl<L: Layout> Agent<L> for Picks {
    fn choose(&mut self, _: Observation<'_, L>, d: &Decision<L>, _: AgentDecision) -> Choice {
        // The loop stops the game before the agent's decision once the choices have run out.
        Choice(self.take(d.len()).expect("a choice left for the agent"))
    }
}

impl Fuzz {
    fn human(&self) -> Seat {
        if self.seed.is_multiple_of(2) {
            Seat::P0
        } else {
            Seat::P1
        }
    }

    fn stops(&self) -> StopsSetting {
        if (self.seed / 2).is_multiple_of(2) {
            StopsSetting::SMART
        } else {
            StopsSetting::EXACT
        }
    }

    /// The game's session, its other seat playing `picks`.
    fn session(&self, picks: &Picks) -> Game {
        let decks = if self.shared {
            [(self.deck)(self.seed), Vec::new()]
        } else {
            [
                (self.deck)(self.seed),
                (self.deck)(self.seed.wrapping_add(1 << 32)),
            ]
        };
        let format = if self.shared {
            Format::SHARED_DECK
        } else {
            Format::CONSTRUCTED
        };
        let table =
            GameTable::new(format, &CARDS, [decks[0].as_slice(), decks[1].as_slice()]).unwrap();
        let state = State::new(&table, self.seed, Profile::SMART).unwrap();
        let random = vellum_search::agent("random").unwrap();
        let stand_in = (random.new)(&table, self.seed, vellum_search::Budget::DEFAULT);
        Game::prepared(
            Prepared {
                table,
                state,
                human: self.human(),
                stops: self.stops(),
                agents: Prepared::across(self.human(), Box::new(picks.clone())),
                stand_in,
                hand_over: None,
                scripted: false,
            },
            SessionId(1),
        )
    }

    /// Plays the game, drawing each update for both seats, and returns the indices it took
    /// with why it failed, if it did: a panic, a session that refused an answer, or a game
    /// stuck in a loop.
    fn play(&self) -> (Vec<u16>, Result<(), String>) {
        let picks = Picks(Arc::new(Mutex::new((self.choices.clone(), Vec::new()))));
        let played = catch_unwind(AssertUnwindSafe(|| {
            let mut game = self.session(&picks);
            let stop = game.stop_flag();
            let mut decisions = 0usize;
            let mut same_state = SameState::default();
            loop {
                // The agent's next decision is not made: the game shows that it stopped.
                if picks.exhausted() {
                    stop.store(true, Ordering::Relaxed);
                }
                let Some(view) = game.next_view() else {
                    return Ok(());
                };
                game.opponent_view();
                match &view.status {
                    Status::Deciding { decision } => {
                        decisions += 1;
                        if decisions > MOST_DECISIONS {
                            return Err(format!(
                                "exceeded {MOST_DECISIONS} decisions (seed {})",
                                self.seed
                            ));
                        }
                        if let Err(count) = same_state.observe(view_hash(&view)) {
                            return Err(format!(
                                "{count} consecutive decisions left the view unchanged (seed {})",
                                self.seed
                            ));
                        }
                        let Some(index) = picks.take(decision.candidates.len()) else {
                            return Ok(());
                        };
                        let answer = game
                            .answer(decision.id, CandidateIndex(index))
                            .map_err(|e| format!("the session refused an answer: {e:?}"))?;
                        game.choose(answer);
                    }
                    Status::Over {
                        outcome: OutcomeView::Stalled { reason },
                    } if *reason != Stall::Turns => {
                        return Err(format!("stalled on {reason:?} (seed {})", self.seed));
                    }
                    _ => {}
                }
            }
        }))
        .unwrap_or_else(|panic| {
            Err(panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|&m| m.to_owned()))
                .map_or_else(|| "a panic".to_owned(), |m| format!("a panic: {m}")))
        });
        let taken = picks.taken();
        let n = taken.len();
        (
            taken,
            played.map_err(|why| format!("after {n} choices: {why}")),
        )
    }
}

/// The generator's randomness: the same for every run, unless `VELLUM_FUZZ_FIRST_SEED` is set,
/// when it starts from that seed so that a run plays games no earlier run did.
fn rng() -> TestRng {
    let first =
        std::env::var("VELLUM_FUZZ_FIRST_SEED").map_or(0, |n| n.parse::<u64>().expect("a seed"));
    rng_from(first)
}

/// The generator's randomness starting from `first`; zero is the fixed default.
fn rng_from(first: u64) -> TestRng {
    if first == 0 {
        return TestRng::deterministic_rng(RngAlgorithm::ChaCha);
    }
    let mut seed = [0u8; 32];
    seed[..8].copy_from_slice(&first.to_le_bytes());
    TestRng::from_seed(RngAlgorithm::ChaCha, &seed)
}

/// Runs `cases` fuzz games of at most `most` choices, deterministically, and returns the game
/// proptest shrank a failure to, with each choice as the index it took, and why it fails.
fn shrink(cases: u32, most: usize, rng: TestRng, deck: Deck) -> Option<(Fuzz, String)> {
    shrink_games(cases, most, rng, deck, false)
}

/// [`shrink`], for shared-deck games when `shared` says so.
fn shrink_games(
    cases: u32,
    most: usize,
    rng: TestRng,
    deck: Deck,
    shared: bool,
) -> Option<(Fuzz, String)> {
    let config = Config {
        cases,
        failure_persistence: None,
        max_shrink_iters: 100_000,
        ..Config::default()
    };
    let mut runner = TestRunner::new_with_rng(config, rng);
    let games =
        (0..u64::from(u32::MAX), vec(any::<u16>(), 0..most)).prop_map(move |(seed, choices)| {
            Fuzz {
                seed,
                deck,
                shared,
                choices,
            }
        });
    match runner.run(&games, |game| game.play().1.map_err(TestCaseError::fail)) {
        Ok(()) => None,
        Err(TestError::Fail(why, game)) => {
            let (choices, _) = game.play();
            Some((
                Fuzz {
                    seed: game.seed,
                    deck,
                    shared,
                    choices,
                },
                why.to_string(),
            ))
        }
        Err(TestError::Abort(why)) => panic!("fuzzing stopped: {why}"),
    }
}

/// How many games to play: `VELLUM_FUZZ_GAMES` when set, for a long run on demand, else
/// `default`.
fn games(default: u32) -> u32 {
    std::env::var("VELLUM_FUZZ_GAMES").map_or(default, |n| n.parse().expect("a game count"))
}

/// Hashes the position and decision without the transient events and animation script that
/// describe how the view was reached, or the decision id assigned by the session.
fn view_hash(view: &PlayerView) -> u64 {
    struct HashWriter<'a>(&'a mut DefaultHasher);
    impl std::io::Write for HashWriter<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.write(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut normalized = view.clone();
    if let Status::Deciding { decision } = &mut normalized.status {
        decision.id = DecisionId {
            session: SessionId(0),
            seq: 0,
        };
    }
    normalized.events.clear();
    normalized.script = None;
    let mut hasher = DefaultHasher::new();
    serde_json::to_writer(HashWriter(&mut hasher), &normalized)
        .expect("PlayerView serializes to JSON");
    hasher.finish()
}

/// The failure as the test prints it.
fn report(game: &Fuzz, why: &str) -> String {
    let stops = if game.stops() == StopsSetting::SMART {
        "smart"
    } else {
        "exact"
    };
    let generator = std::env::var("VELLUM_FUZZ_FIRST_SEED").unwrap_or_else(|_| "0".to_owned());
    let cases = games(3);
    let thread = std::thread::current();
    let test = thread
        .name()
        .unwrap_or("fuzz::session_games_keep_the_script_checks");
    format!(
        "seed {} (human P{}, {stops} stops), choices {:?}: {why}\nrepeat generator: VELLUM_FUZZ_FIRST_SEED={generator} VELLUM_FUZZ_GAMES={cases} cargo test -p vellum_session --test session {test} -- --exact --include-ignored",
        game.seed,
        game.human().get(),
        game.choices
    )
}

/// Every script of every update of every fuzz game, for both seats, replays to its view and
/// keeps the rule invariants. Only the nightly's `just fuzz` runs it, at length: in 30 days of
/// slow CI it caught nothing, for about 4.5 CPU seconds a run.
#[test]
#[ignore = "a handful of session games, about 4.5 CPU seconds: `just fuzz` plays them"]
fn session_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink(games(3), MOST_CHOICES, rng(), fuzz_deck) {
        panic!("{}", report(&game, &why));
    }
}

/// The same, with decks dealt from the keystones that change the shape of a turn or a game
/// ([`turn_and_game_deck`]), so that the session's views and scripts meet a repeated step, an
/// ended turn, an extra turn, a restart and a subgame far more often than in decks dealt from
/// every card.
/// The same, with decks dealt from the keystone families of card shapes and face-down cards
/// ([`card_shape_deck`]), so that the session's views and scripts meet split, fused, Adventure,
/// prototyped, transformed, flipped, melded and face-down cards, Sagas, Classes and Cases far
/// more often than in decks dealt from every card.
#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn card_shape_keystone_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink(games(3), MOST_CHOICES, rng(), card_shape_deck) {
        panic!("{}", report(&game, &why));
    }
}

#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn turn_and_game_keystone_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink(games(3), MOST_CHOICES, rng(), turn_and_game_deck) {
        panic!("{}", report(&game, &why));
    }
}

#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn casting_and_combat_keystone_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink(games(3), MOST_CHOICES, rng(), casting_and_combat_deck) {
        panic!("{}", report(&game, &why));
    }
}

/// The same, with decks dealt from every keystone and partner of every family together
/// ([`pool_deck`]), so that the views and scripts meet cards of different families on the
/// battlefield at once, which decks of one family never hold.
#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn keystone_pool_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink(games(3), MOST_CHOICES, rng(), pool_deck) {
        panic!("{}", report(&game, &why));
    }
}

/// The 80-card shared library of the shared-deck format, whatever the seed.
fn forgetful_fish(_: u64) -> Vec<(u8, &'static str)> {
    FORGETFUL_FISH.to_vec()
}

/// The same, with shared-deck games of [`FORGETFUL_FISH`]: both players draw from one library
/// and put cards in one graveyard, so that every script names the shared piles and the player
/// who acts on them.
#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn shared_deck_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink_games(games(3), MOST_CHOICES, rng(), forgetful_fish, true) {
        panic!("{}", report(&game, &why));
    }
}

/// The shared library of a pool game: the two decks a per-player game of the seed deals from
/// every keystone family together, joined ([`shared_deck`]).
fn shared_pool_deck(seed: u64) -> Vec<(u8, &'static str)> {
    shared_deck(seed, pool_deck)
}

/// The same, with shared-deck games dealt from every keystone family together, so that the
/// views and scripts meet cards of every family leaving and entering the shared piles.
#[test]
#[ignore = "a handful of session games: `just fuzz` plays them"]
fn shared_pool_games_keep_the_script_checks() {
    if let Some((game, why)) = shrink_games(games(3), MOST_CHOICES, rng(), shared_pool_deck, true) {
        panic!("{}", report(&game, &why));
    }
}

/// A game the fuzzer once panicked in, reading face 1 of a one-face card definition. It plays
/// to the end of its choices now, and the session accepts every answer.
#[test]
fn the_game_that_read_an_invalid_face_replays() {
    let game = Fuzz {
        seed: 2_226_390_732,
        deck: fuzz_deck,
        shared: false,
        choices: vec![
            1, 1, 1, 1, 0, 1, 1, 0, 3, 1, 2, 1, 0, 2, 1, 1, 2, 1, 2, 0, 0, 2, 0, 3, 3, 2, 0, 0, 1,
            4, 1, 7, 5, 3, 4, 0, 0, 1, 2, 0, 3, 1, 3, 3, 0, 0, 1, 6, 9, 8, 8, 4, 3, 4, 4, 3, 1, 3,
            1, 1, 5, 5, 3, 1, 3, 0, 2, 4, 0, 2, 0, 0, 0, 0, 5, 1, 7, 0, 0, 5, 0, 1, 3, 2,
        ],
    };
    let (taken, result) = game.play();
    println!("took {} of {} choices", taken.len(), game.choices.len());
    assert_eq!(result, Ok(()), "{}", report(&game, "failed"));
}

/// A game the fuzzer once failed in: a player Forked a Time Stop, and the copy ended the turn.
/// The rules exiled the spells on the stack before they removed an ability there, so the
/// script credited that ability's removal to the copy, which had already ceased to exist.
#[test]
fn the_game_that_forked_a_time_stop_replays() {
    let game = Fuzz {
        seed: 3_812_001_089,
        deck: pool_deck,
        shared: false,
        choices: vec![
            0, 1, 1, 0, 3, 0, 2, 1, 3, 1, 2, 1, 0, 0, 2, 0, 0, 5, 1, 3, 0, 0, 1, 6, 2, 0, 0, 0, 1,
            1, 0, 1, 0, 0, 3, 3, 1, 2, 1, 0, 1, 2, 1, 0, 4, 4, 5, 2, 0, 0, 2, 0, 1, 3, 0, 1, 2, 0,
            2, 0, 0, 1, 1, 3, 1, 1, 0, 1, 4, 4, 4, 4, 2, 0, 0, 1, 0, 0, 2, 0, 1, 0, 1, 1, 0, 1, 0,
            2, 0, 1, 3, 1, 1, 1, 1, 2, 1, 2, 1, 0, 0, 1, 2, 1, 1, 0, 0, 2, 3, 2, 2, 2, 0, 0, 0, 1,
            2, 1, 0, 0, 1, 6, 0, 1, 0, 1, 1, 1, 0, 1, 0, 6, 1, 5, 5, 5, 1, 3, 0, 0, 0, 0, 1, 2, 1,
            0, 0, 0, 12, 11, 3, 1, 5, 3, 0, 0, 0, 2, 0, 5, 0, 1, 1, 4, 0, 0, 1, 3, 0, 2, 3, 1, 4,
            3, 4, 0, 1, 0, 0, 1, 0, 0, 8, 0, 1, 1,
        ],
    };
    let (taken, result) = game.play();
    println!("took {} of {} choices", taken.len(), game.choices.len());
    assert_eq!(result, Ok(()), "{}", report(&game, "failed"));
}
