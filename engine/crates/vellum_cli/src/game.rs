//! A headless game between two named agents, seeded, optionally checking the invariants at
//! every decision and writing a transcript. Game `seed` plays the test deck pairing of its seed
//! ([`pairing_table`]) unless a deck both seats play is named ([`table`]).

use std::path::Path;
use std::sync::OnceLock;

use vellum_card_names::decks::{NamedDeck, TEST_DECKS, named};
use vellum_engine::event::Event;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{Format, GameTable, Outcome, Profile, Replay, Scratch, Small, State, Step};
use vellum_engine::{apply, next, observe, view};
use vellum_search::{
    Agent, AgentDecision, Budget, Family, GameAgent, LongSearch, Settings, Widening, find_agent,
};

use crate::Catalog;
use crate::fixture::start_decks;
use crate::transcript::Transcript;

/// The table of a game whose seats play `decks`, each with its sideboard. A shared deck
/// (`NamedDeck::shared`) named for both seats makes a game of the shared-deck format, whose
/// one library is the first seat's list.
///
/// # Panics
///
/// If the decks name a card the catalog does not hold, or mix a shared deck with another.
pub fn table_for(catalog: &Catalog, decks: [&NamedDeck; 2]) -> GameTable {
    let [first, second] = decks;
    let built = if first.shared {
        assert_eq!(first, second, "a shared deck is played by both seats");
        GameTable::new(Format::SHARED_DECK, catalog.cards, [first.list, &[]])
    } else {
        GameTable::with_sideboards(
            Format::CONSTRUCTED,
            catalog.cards,
            [first.list, second.list],
            [first.sideboard, second.sideboard],
        )
    };
    built.expect("a named deck's table")
}

/// The test decks the CLI's game commands play: those of `decks::TEST_DECKS` whose game fits
/// the [`Small`] layout. The commands play, log and replay their games in `Small` only, so a
/// deck larger than `Small` holds (a 61-card list) is left out until they can widen a game
/// into `Large` as the app's sessions do.
pub fn playable_test_decks(catalog: &Catalog) -> &'static [&'static str] {
    static PLAYABLE: OnceLock<Vec<&'static str>> = OnceLock::new();
    PLAYABLE.get_or_init(|| {
        TEST_DECKS
            .iter()
            .copied()
            .filter(|&key| {
                let deck = named(key).expect("every key of TEST_DECKS is a deck");
                let t = table_for(catalog, [&deck, &deck]);
                State::<Small>::new(&t, 0, Profile::SMART).is_ok()
            })
            .collect()
    })
}

/// The keys of the two decks game `seed` plays: walks every ordered pair of
/// [`playable_test_decks`] (mirrors included) as `seed` increases, as `decks::test_pairing`
/// walks `decks::TEST_DECKS`. With `n` decks, seed `s` pairs deck `(s / n) % n` with deck
/// `s % n`.
pub fn pairing_keys(catalog: &Catalog, seed: u64) -> [&'static str; 2] {
    let list = playable_test_decks(catalog);
    let len = list.len() as u64;
    let at = |i: u64| list[usize::try_from(i % len).expect("an index into the test decks")];
    [at(seed / len), at(seed)]
}

/// The keys and table of game `seed`'s test deck pairing ([`pairing_keys`]).
pub fn pairing_table(catalog: &Catalog, seed: u64) -> ([&'static str; 2], GameTable) {
    let keys = pairing_keys(catalog, seed);
    let [first, second] = keys.map(|k| named(k).expect("a test deck"));
    (keys, table_for(catalog, [&first, &second]))
}

/// The deck keys and table of game `seed` of a command run: both seats play `deck` if one is
/// named, and otherwise the test deck pairing of the seed ([`pairing_table`]).
pub fn game_table(
    catalog: &'static Catalog,
    deck: Option<&str>,
    seed: u64,
) -> Result<([String; 2], GameTable), String> {
    if let Some(deck) = deck {
        return Ok(([deck.to_owned(), deck.to_owned()], table(catalog, deck)?));
    }
    let (keys, t) = pairing_table(catalog, seed);
    Ok((keys.map(str::to_owned), t))
}

/// The table of a game with the deck named `deck` in both seats, by the deck names of a
/// fixture ([`crate::fixture::start_decks`]): a key `decks::named` knows, such as one of
/// `decks::TEST_DECKS`, or `fuzz:<seed>`, for a game of two libraries; `forgetful-fish` or
/// `shared-fuzz:<seed>` for the shared-deck format.
pub fn table(catalog: &'static Catalog, deck: &str) -> Result<GameTable, String> {
    keyed_table(catalog, &[deck.to_owned(), deck.to_owned()])
}

/// The table of a game whose seats played the decks `keys` names, as a command that saved the
/// game recorded them: each a fixture's deck name ([`table`]).
pub fn keyed_table(catalog: &'static Catalog, keys: &[String; 2]) -> Result<GameTable, String> {
    if let [Some(first), Some(second)] = keys.each_ref().map(|k| named(k))
        && (first.shared == second.shared)
        && (!first.shared || first == second)
    {
        return Ok(table_for(catalog, [&first, &second]));
    }
    let (format, decks) = start_decks(catalog, keys)?;
    let list = |deck: &[(u8, String)]| {
        deck.iter()
            .map(|(n, name)| {
                let def = catalog.cards.get(name);
                def.map(|def| (*n, def.name))
                    .ok_or_else(|| format!("no card is named {name:?}"))
            })
            .collect::<Result<Vec<_>, String>>()
    };
    let [first, second] = [list(&decks[0])?, list(&decks[1])?];
    GameTable::new(format, catalog.cards, [first.as_slice(), second.as_slice()])
        .map_err(|e| format!("decks {keys:?}: {e:?}"))
}

/// The table of the game or position saved at `path`, from the deck keys saved with it. A file
/// saved with no keys was made before games played the test decks, when every game was the
/// mirror of a deck that has since been removed.
pub fn saved_table(
    catalog: &'static Catalog,
    path: &Path,
    keys: Option<&[String; 2]>,
) -> Result<GameTable, String> {
    let keys = keys.ok_or_else(|| removed_deck(path))?;
    keyed_table(catalog, keys).map_err(|e| format!("{}: {e}", path.display()))
}

/// The error for a saved file that names no decks ([`saved_table`]).
pub fn removed_deck(path: &Path) -> String {
    format!(
        "{}: made with the removed WU Control deck; regenerate it",
        path.display()
    )
}

/// The table the position-reading commands still replay their saved games and positions on,
/// until they read the deck keys saved beside them ([`saved_table`]). Remove it with them.
#[doc(hidden)]
pub fn mirror(catalog: &Catalog) -> GameTable {
    let deck = vellum_card_names::decks::default_deck();
    let list: Vec<(u8, &'static str)> = deck
        .iter()
        .map(|(n, name)| (*n, catalog.cards.get(name).expect("a deck card").name))
        .collect();
    GameTable::new(Format::CONSTRUCTED, catalog.cards, [&list, &list]).expect("the old table")
}

/// How a game went.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    pub outcome: Outcome,
    /// The turn the game ended on.
    pub turns: u16,
    pub decisions: u32,
}

/// The seeds of game `seed`'s agents, each seat's from its own stream.
pub fn seat_seeds(seed: u64) -> [u64; 2] {
    let mut rng = SplitMix64::new(seed ^ 0xa9e1_7c3b_55d0_e4f1);
    [rng.next_u64(), rng.next_u64()]
}

/// The agents named for each seat, built for game `seed`, a searching one with `budget`.
pub fn agents(
    t: &GameTable,
    names: [&str; 2],
    seed: u64,
    budget: Budget,
) -> Result<[Box<dyn Agent + Send>; 2], String> {
    let seeds = seat_seeds(seed);
    let build = |seat: usize| {
        let name = names[seat];
        let fixed = find_agent(name)?;
        // Games may run one to a core, so a long-think entrant searches on one thread.
        if let Some(built) = entrant(t, name, seeds[seat], 1) {
            return built.map(|a| a as Box<dyn Agent + Send>);
        }
        let info = fixed.ok_or_else(|| {
            let known: Vec<&str> = vellum_search::AGENTS.iter().map(|a| a.name).collect();
            format!("no agent is named {name:?} (agents: {})", known.join(", "))
        })?;
        Ok::<_, String>((info.new)(t, seeds[seat], budget))
    };
    Ok([build(0)?, build(1)?])
}

/// A long-think entrant, named as the long-think arena named them (`family@budget`, as
/// `pimc18/omniscient/rollout/tuned/anchor+mid@3M`), for a game from `seed`, searching on
/// `threads`; none if `name` is not of that form.
pub fn entrant(
    t: &GameTable,
    name: &str,
    seed: u64,
    threads: u32,
) -> Option<Result<Box<dyn GameAgent + Send>, String>> {
    let (family, budget) = name.split_once('@')?;
    let built = family.parse::<Family>().and_then(|family| {
        let work = parse_work(budget).ok_or_else(|| format!("{name:?}: no budget {budget:?}"))?;
        let settings = Settings {
            family,
            work,
            threads,
            miniature: None,
        };
        Ok(
            Box::new(Widening::new(LongSearch::<Small>::new(t, settings, seed)))
                as Box<dyn GameAgent + Send>,
        )
    });
    Some(built)
}

pub use vellum_search::parse_work;

/// Plays game `seed` to its end, under the smart stops, searching agents with `budget`. With
/// `check`, the invariants are checked at every decision; they are always checked at the
/// end.
pub fn play(
    t: &GameTable,
    seed: u64,
    names: [&str; 2],
    budget: Budget,
    check: bool,
    mut transcript: Option<&mut Transcript>,
) -> Result<Played, String> {
    let mut agents = agents(t, names, seed, budget)?;
    let mut s = State::new(t, seed, Profile::SMART).map_err(|e| e.to_string())?;
    // A transcript tells what happened between decisions, from the engine's events.
    let mut x = if transcript.is_some() {
        Scratch::recording()
    } else {
        Scratch::new()
    };
    let mut decisions = 0;
    let mut asked = [AgentDecision(0); 2];
    let violation = |s: &State, at: &str| {
        s.check_invariants(t)
            .map_err(|v| format!("seed {seed}: invariant violated {at}: {v:?}"))
    };
    let outcome = loop {
        match next(&mut s, t, &mut x, &mut Replay) {
            Step::Over(outcome) => break outcome,
            Step::Decide(d) => {
                decisions += 1;
                if check {
                    violation(&s, &format!("at decision {decisions}"))?;
                }
                let happened: Vec<Event> = x.events.drain().collect();
                // A paused resolution is seen where its body stopped (§7.3).
                let i = d.decider.index();
                let c = agents[i].choose(observe(&s, t, &mut x, d.decider), &d, asked[i].take());
                if let Some(tr) = transcript.as_deref_mut() {
                    tr.decision(t, view(&s, t, &mut x), &d, c, &happened);
                }
                apply(&mut s, t, &mut x, &mut Replay, c);
            }
        }
    };
    violation(&s, "at the end")?;
    if let Some(tr) = transcript {
        let happened: Vec<Event> = x.events.drain().collect();
        tr.end(t, &s, outcome, &happened);
    }
    Ok(Played {
        outcome,
        turns: s.turn().number(),
        decisions,
    })
}
