//! A headless game between two named agents, seeded, optionally checking the invariants at
//! every decision and writing a transcript. Game `seed` plays the test deck pairing of its seed
//! ([`pairing_table`]) unless a deck both seats play is named ([`table`]).

use std::io::Write as _;
use std::path::Path;

use vellum_card_names::decks::{NamedDeck, named, test_pairing, test_pairing_keys};
use vellum_engine::event::Event;
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Format, GameTable, Large, Layout, Outcome, Profile, Replay, Scratch, Small, StallReason, State,
    Step,
};
use vellum_engine::{PlayerSet, Seat};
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

/// The keys and table of game `seed`'s test deck pairing (`decks::test_pairing`), which
/// walks every ordered pair of `decks::TEST_DECKS` as `seed` increases. A pairing whose decks
/// do not fit the [`Small`] layout is played in [`Large`] ([`play`]).
pub fn pairing_table(catalog: &Catalog, seed: u64) -> ([&'static str; 2], GameTable) {
    let [first, second] = test_pairing(seed);
    let keys = test_pairing_keys(seed);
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

/// The table of a Commander game whose seats play the decks `keys` names, one a seat, from
/// two to `Seat::MAX` of them. Each must be a deck with a commander, such as the test-bed
/// decks `commander-adeline`, `commander-urza`, `commander-reki` and `commander-griselbrand`.
pub fn commander_table(catalog: &'static Catalog, keys: &[String]) -> Result<GameTable, String> {
    if !(2..=Seat::MAX).contains(&keys.len()) {
        return Err(format!(
            "a Commander game has 2 to {} seats, not {}",
            Seat::MAX,
            keys.len()
        ));
    }
    let decks = keys
        .iter()
        .map(|key| {
            let deck = named(key).ok_or_else(|| format!("no deck is named {key:?}"))?;
            let commander = deck
                .commander
                .ok_or_else(|| format!("deck {key:?} has no commander"))?;
            Ok((deck, [(1, commander)]))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let lists: Vec<&[(u8, &str)]> = decks.iter().map(|(deck, _)| deck.list).collect();
    let leaders: Vec<&[(u8, &str)]> = decks.iter().map(|(_, leader)| leader.as_slice()).collect();
    GameTable::with_commanders(Format::COMMANDER, catalog.cards, &lists, &leaders, &[])
        .map_err(|e| format!("decks {keys:?}: {e:?}"))
}

/// The seat across the table in a game of two, for a tool that only plays two seats.
pub fn across(t: &GameTable, seat: Seat) -> Result<Seat, String> {
    only_two_seats(t)?;
    [Seat::P0, Seat::P1]
        .into_iter()
        .find(|&other| other != seat)
        .ok_or_else(|| format!("seat {} has no seat across the table", seat.index()))
}

/// Refuses a game of more than two seats, for a tool whose meaning is two players: its
/// saves, fixtures and fitted weights are all for a game of two.
pub fn only_two_seats(t: &GameTable) -> Result<(), String> {
    match t.seats() {
        2 => Ok(()),
        n => Err(format!(
            "this tool plays two-player games only, and the game has {n} seats"
        )),
    }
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
        "{}: names no decks, so it was made before decks were recorded; regenerate it",
        path.display()
    )
}

/// How a game went.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    pub outcome: Outcome,
    /// The players still in the game at its end, whom a draw is shared among.
    pub survivors: PlayerSet,
    /// The turn the game ended on.
    pub turns: u16,
    pub decisions: u32,
}

/// The seeds of game `seed`'s agents, each seat's from its own stream.
pub fn seat_seeds(seed: u64) -> [u64; 2] {
    let [first, second, ..] = pod_seeds(seed);
    [first, second]
}

/// The seeds of game `seed`'s agents at a table of up to `Seat::MAX` seats: the first two are
/// [`seat_seeds`].
pub fn pod_seeds(seed: u64) -> [u64; Seat::MAX] {
    let mut rng = SplitMix64::new(seed ^ 0xa9e1_7c3b_55d0_e4f1);
    std::array::from_fn(|_| rng.next_u64())
}

/// The agents named for each seat, built for game `seed`, a searching one with `budget`.
/// `names` holds one name for each seat of `t`.
pub fn agents(
    t: &GameTable,
    names: &[&str],
    seed: u64,
    budget: Budget,
) -> Result<Vec<Box<dyn GameAgent + Send>>, String> {
    if names.len() != usize::from(t.seats()) {
        return Err(format!(
            "the game has {} seats and {} agents were named",
            t.seats(),
            names.len()
        ));
    }
    let seeds = pod_seeds(seed);
    let build = |seat: usize| {
        let name = names[seat];
        let fixed = find_agent(name)?;
        // Games may run one to a core, so a long-think entrant searches on one thread.
        if let Some(built) = entrant(t, name, seeds[seat], 1) {
            return built;
        }
        let info = fixed.ok_or_else(|| {
            let known: Vec<&str> = vellum_search::AGENTS.iter().map(|a| a.name).collect();
            format!("no agent is named {name:?} (agents: {})", known.join(", "))
        })?;
        Ok::<_, String>((info.new)(t, seeds[seat], budget))
    };
    (0..names.len()).map(build).collect()
}

/// A long-think entrant, named as the long-think arena named them (`family@budget`, as
/// `pimc18/omniscient/rollout/tuned/anchor+mid@3M`) or as the adaptive opponent
/// (`adaptive-v1`, `adaptive-v1@3M`), for a game from `seed`, searching on `threads`; none if
/// `name` is neither.
pub fn entrant(
    t: &GameTable,
    name: &str,
    seed: u64,
    threads: u32,
) -> Option<Result<Box<dyn GameAgent + Send>, String>> {
    // The adaptive opponent with step limits only, so that a seed reproduces the game.
    if let Some(work) = vellum_search::adaptive_work(name) {
        return Some(Ok(vellum_search::adaptive(t, seed, work, threads, None)));
    }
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

/// What the caller of [`play_watched`] asks of a game besides playing it: a turn to stop at,
/// and a record of every decision, to find where a slow game spends its time.
#[derive(Default)]
pub struct Watch {
    /// The last turn played: the game stops when a later turn starts, with the outcome
    /// `Stalled(Turns)`.
    pub max_turns: Option<u16>,
    /// Where each decision is written as it is made, one tab-separated line a decision after
    /// a header line: the deciding seat, the turn, the wall time in milliseconds the agent took
    /// to choose, the engine steps its search spent (blank for an agent that answered without
    /// searching), the number of legal actions it chose among and the kind of decision.
    pub decisions: Option<Box<dyn std::io::Write>>,
    /// Whether to report each new turn as the run's progress ([`crate::progress`]), so a game
    /// of hours under `ignite run --hang-limit` is not taken for a stuck one.
    pub progress: bool,
}

/// Plays game `seed` to its end, under the smart stops, searching agents with `budget`. With
/// `check`, the invariants are checked at every decision; they are always checked at the
/// end. A game whose decks do not fit the [`Small`] layout (a deck of more than 100 cards) is played in
/// [`Large`] from the start, as the app's sessions start it.
pub fn play(
    t: &GameTable,
    seed: u64,
    names: &[&str],
    budget: Budget,
    check: bool,
    transcript: Option<&mut Transcript>,
) -> Result<Played, String> {
    play_watched(
        t,
        seed,
        names,
        budget,
        check,
        transcript,
        &mut Watch::default(),
    )
}

/// [`play`], stopping and measuring as `watch` asks.
pub fn play_watched(
    t: &GameTable,
    seed: u64,
    names: &[&str],
    budget: Budget,
    check: bool,
    transcript: Option<&mut Transcript>,
    watch: &mut Watch,
) -> Result<Played, String> {
    let mut agents = agents(t, names, seed, budget)?;
    if let Ok(s) = State::<Small>::deal(t, seed, Profile::SMART) {
        play_in(t, s, seed, &mut agents, check, transcript, watch)
    } else {
        let s = State::<Large>::deal(t, seed, Profile::SMART).map_err(|e| e.to_string())?;
        play_in(t, s, seed, &mut agents, check, transcript, watch)
    }
}

/// Plays `s`, game `seed`, to its end in its layout, as [`play`] does.
fn play_in<L: Layout>(
    t: &GameTable,
    mut s: State<L>,
    seed: u64,
    agents: &mut [Box<dyn GameAgent + Send>],
    check: bool,
    mut transcript: Option<&mut Transcript>,
    watch: &mut Watch,
) -> Result<Played, String>
where
    dyn GameAgent + Send: Agent<L>,
{
    // A transcript tells what happened between decisions, from the engine's events.
    let mut x = if transcript.is_some() {
        Scratch::<L>::recording()
    } else {
        Scratch::<L>::new()
    };
    if let Some(out) = &mut watch.decisions {
        writeln!(out, "seat\tturn\twall_ms\twork\tlegal\tkind")
            .map_err(|e| format!("writing a decision: {e}"))?;
    }
    let mut decisions = 0;
    let mut reported = 0;
    let mut asked = vec![AgentDecision(0); agents.len()];
    let violation = |s: &State<L>, at: &str| {
        s.check_invariants(t)
            .map_err(|v| format!("seed {seed}: invariant violated {at}: {v:?}"))
    };
    let outcome = loop {
        match next(&mut s, t, &mut x, &mut Replay) {
            Step::Over(outcome) => break outcome,
            Step::Decide(_) if watch.max_turns.is_some_and(|m| s.turn().number() > m) => {
                break Outcome::Stalled(StallReason::Turns);
            }
            Step::Decide(d) => {
                decisions += 1;
                if watch.progress && s.turn().number() != reported {
                    reported = s.turn().number();
                    crate::progress::report(&format!("turn {reported}, decision {decisions}"));
                }
                if check {
                    violation(&s, &format!("at decision {decisions}"))?;
                }
                let happened: Vec<Event<L>> = x.events.drain().collect();
                // A paused resolution is seen where its body stopped (§7.3).
                let i = d.decider.index();
                let at = asked[i].take();
                let started = std::time::Instant::now();
                let c =
                    Agent::<L>::choose(&mut *agents[i], observe(&s, t, &mut x, d.decider), &d, at);
                if let Some(out) = &mut watch.decisions {
                    let wall = started.elapsed().as_secs_f64() * 1000.0;
                    // An agent that answered without searching may still hold an earlier
                    // decision's search.
                    let work = Agent::<L>::last_search(&*agents[i])
                        .filter(|search| search.decision == at)
                        .map_or(String::new(), |search| search.work.to_string());
                    let (turn, legal, kind) = (s.turn().number(), d.len(), d.kind);
                    writeln!(out, "{i}\t{turn}\t{wall:.1}\t{work}\t{legal}\t{kind:?}")
                        .and_then(|()| out.flush())
                        .map_err(|e| format!("writing a decision: {e}"))?;
                }
                if let Some(tr) = transcript.as_deref_mut() {
                    tr.decision(t, view(&s, t, &mut x), &d, c, &happened);
                }
                apply(&mut s, t, &mut x, &mut Replay, c);
            }
        }
    };
    violation(&s, "at the end")?;
    if let Some(tr) = transcript {
        let happened: Vec<Event<L>> = x.events.drain().collect();
        tr.end(t, &s, outcome, &happened);
    }
    Ok(Played {
        outcome,
        survivors: s.players(),
        turns: s.turn().number(),
        decisions,
    })
}
