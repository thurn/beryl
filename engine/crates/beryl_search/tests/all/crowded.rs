//! Games in [`Large`] that start with more than 255 permanents on the battlefield, so that
//! counts, amounts and target lists can grow past the room [`Small`](beryl_engine::Small)
//! gives them.
//!
//! `Large` grows each of its queues, so no capacity may run out in it. Three bugs in a row
//! were code that kept a fixed limit of `Small`'s in `Large` as well: a row of eight target
//! places, a count of a byte, and a plain counter of four restricted mana sources (see
//! `docs/bugs.md`). Each was found by a test written for one card, because random games of
//! 60-card decks seldom reach those numbers. Here every game starts past them, and a fixed
//! limit left in `Large` ends it `Stalled(Capacity)`, which fails the test, or trips a debug
//! assertion.

use std::collections::HashMap;

use crate::common::{agents, games, play, seeds};
use beryl_cards::decks::{VINTAGE_WU_CONTROL, WU_CONTROL, fuzz_deck};
use beryl_cards::{CARDS, names};
use beryl_engine::card::{AbilityKind, Face, FaceIx, Types};
use beryl_engine::state::CounterKind;
use beryl_engine::{
    Format, GameTable, Large, LargeSlot, Layout, Outcome, Profile, Scratch, Seat, SlotId,
    StallReason, State, Zone,
};

/// The cards in each deck: as many as one player's slots in `Large` hold.
const DECK: usize = LargeSlot::DECK_SLOTS;

/// The most permanents each player starts with. Two players' are past 255 together, so a
/// count of the permanents on the battlefield does not fit in a byte.
const PERMANENTS: usize = 140;

/// A creature whose only ability is a keyword (delve), which stands on the battlefield and
/// does little else. Each deck starts with [`FILLERS`] of it, all on the battlefield, so that
/// two players' permanents are past 255 whatever else the decks hold.
const FILLER: &str = names::GURMAG_ANGLER;
const FILLERS: usize = 60;

/// The most lands and permanents with a mana ability each player starts with: enough for a
/// fifth restricted source where the deck has one. The rest stay in the library and are
/// played as the game goes. Dozens of mana sources with several products each would make
/// every payment take minutes, as the mana solver tries each way of choosing what they all
/// make (`pays_from_units_with` in `beryl_rules`' `mana/rich`).
const MANA_SOURCES: usize = 6;

/// The decks a crowded deck of game `seed` is made of, one after another: fuzz decks
/// drawn from `seed`, or where `fixed`, the two fixed test decks in turn, which do not change
/// as cards are written.
fn decks_of(seed: u64, fixed: bool, player: u64) -> impl Iterator<Item = (u8, &'static str)> {
    (0..).flat_map(move |i: u64| {
        if fixed {
            [WU_CONTROL, VINTAGE_WU_CONTROL][((i + player) % 2) as usize].to_vec()
        } else {
            fuzz_deck(seed.wrapping_add((2 * i + player) << 32))
        }
    })
}

/// A game between two decks of [`DECK`] cards: [`FILLERS`] of [`FILLER`], then the cards of
/// [`decks_of`].
fn table(seed: u64, fixed: bool) -> GameTable {
    let deck = |player: u64| -> Vec<(u8, &'static str)> {
        let fillers = std::iter::repeat_n((1, FILLER), FILLERS);
        let rest = decks_of(seed, fixed, player)
            .flat_map(|(count, name)| (0..count).map(move |_| (1, name)));
        fillers.chain(rest).take(DECK).collect()
    };
    let decks = [deck(0), deck(1)];
    GameTable::new(
        Format::CONSTRUCTED,
        &CARDS,
        [decks[0].as_slice(), decks[1].as_slice()],
    )
    .unwrap()
}

/// Whether `face` is a land or has a mana ability.
fn makes_mana(face: &Face) -> bool {
    face.types.intersects(Types::LAND)
        || face.abilities.iter().any(|a| a.kind() == AbilityKind::Mana)
}

/// Game `seed` dealt in `Large`, with up to [`PERMANENTS`] of each player's permanent cards
/// moved from their library onto the battlefield before the game begins, as a scenario's
/// setup puts its permanents there: every [`FILLER`], up to [`MANA_SOURCES`] lands and
/// permanents with a mana ability, and as many other permanents as there are room for. A
/// planeswalker gets its printed loyalty
/// ([CR 306.5b](https://yawgatog.com/resources/magic-rules/#R3065b)): it "enters with a
/// number of loyalty counters on it equal to its printed loyalty number."
fn crowded(seed: u64, fixed: bool) -> (GameTable, State<Large>) {
    let t = table(seed, fixed);
    let profile = if seed.is_multiple_of(2) {
        Profile::EXACT
    } else {
        Profile::SMART
    };
    let mut s: State<Large> = State::deal(&t, seed, profile).unwrap();
    for p in Seat::BOTH {
        let filler = |slot: LargeSlot| t.def(s.card_really_is(slot)).name == FILLER;
        let mut sources = 0;
        let mut permanents: Vec<LargeSlot> = s
            .library(p)
            .iter()
            .copied()
            .filter(|&slot| {
                let face = t.def(s.card_really_is(slot)).face(FaceIx::FRONT);
                if !face.types.intersects(Types::PERMANENT) {
                    return false;
                }
                if !makes_mana(face) {
                    return true;
                }
                sources += 1;
                sources <= MANA_SOURCES
            })
            .collect();
        // The fillers first, so that every one of them is placed.
        permanents.sort_by_key(|&slot| !filler(slot));
        permanents.truncate(PERMANENTS);
        for slot in permanents {
            s.board().place(slot, Zone::Battlefield).unwrap();
            if let Some(n) = t.def(s.card_really_is(slot)).face(FaceIx::FRONT).loyalty {
                s.board()
                    .set_counters(
                        slot,
                        CounterKind::Loyalty,
                        <Large as Layout>::Count::from(n),
                    )
                    .unwrap();
            }
        }
    }
    (t, s)
}

/// Plays crowded game `seed` to its end with random agents, checking the invariants at every
/// decision, and fails if a capacity ran out.
fn plays_on(seed: u64, fixed: bool, kinds: &mut HashMap<String, u64>) {
    let (t, mut s) = crowded(seed, fixed);
    let on_battlefield = s.battlefield().len();
    assert!(
        on_battlefield > 255,
        "seed {seed}: only {on_battlefield} permanents to start"
    );
    let outcome = play(
        &t,
        &mut s,
        &mut Scratch::new(),
        &mut agents(seed),
        |s, d| {
            *kinds.entry(format!("{:?}", d.kind)).or_default() += 1;
            assert!(!d.is_empty(), "seed {seed}: {d:?}");
            s.check_invariants(&t)
                .unwrap_or_else(|v| panic!("seed {seed}: {v:?}"));
        },
    );
    assert_ne!(
        outcome,
        Outcome::Stalled(StallReason::Capacity),
        "seed {seed}: a capacity ran out in Large"
    );
}

/// Crowded games between the fixed decks, so that every test run plays past `Small`'s room.
#[test]
fn crowded_games_of_the_fixed_decks_play_on_in_large() {
    for seed in 0..2 {
        plays_on(seed, true, &mut HashMap::new());
    }
}

/// Crowded games between fuzz decks. Not yet in `just fuzz`: the mana solver keeps a fixed
/// table of 16 classes of mana sources in `Large` as well (`CLASSES` in `beryl_rules`'
/// `mana`), and a player who controls more classes than that stalls some of these games.
#[test]
#[ignore = "4 crowded games of fuzz decks; BERYL_FUZZ_GAMES=<n> plays n/16"]
fn crowded_games_of_fuzz_decks_never_run_out_in_large() {
    let n = games(64) / 16;
    let mut kinds = HashMap::new();
    for seed in seeds(n) {
        plays_on(seed, false, &mut kinds);
    }
    if std::env::var_os("BERYL_FUZZ_GAMES").is_some() {
        println!("{n} crowded games, decisions by kind: {kinds:?}");
    }
}
