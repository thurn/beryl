//! The champion benchmark's corpus: positions from the eight Legacy decks the app offers, every
//! pairing of them, and from Dandân, at which the champion (`APP_OPPONENT`) is measured making
//! real decisions.
//!
//! Each pairing of two decks ([`PAIRINGS`]) has one position of each [`Kind`]: a `turn`, where
//! the active player has their first real choice in their precombat main phase and the
//! champion runs its budgeted turn search, and a `reply`, where the player who is not active
//! has their first real choice of that turn and the champion runs PIMC. Dandân has four of
//! each kind. A position is a turn-start [`Checkpoint`] cut from a game the champion played
//! against itself, with the seed and the kind; `lucca-corpus` plays those games and writes the
//! files under [`corpus_dir`], which are committed and pinned by the test
//! `corpus_never_changes`.
//!
//! A position becomes a decision by [`reach`], the same way in the generator, the benchmarks
//! and the tests: a new game of the position's seed arranged as the checkpoint stood
//! ([`vellum_session::checkpoint::start`]), played on by the rollout policy under the smart
//! stops to the first decision of the position's kind with at least two candidates.
//!
//! [`decide`] holds what the benchmarks measure: a fresh champion making each reached
//! decision at [`WORK`] steps with the world counts of [`MINIATURE`], whose comments give the
//! phase shares the settings were chosen by. [`profile`] holds the ungated subjects the
//! decisions are made of: rollouts, the engine and the rollout policy.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vellum_cards::CARDS;
use vellum_cards::decks::{FORGETFUL_FISH, named};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Decision, DecisionKind, Format, GameTable, Large, Layout, Observation, Outcome, Replay,
    Scratch, Seat, Small, StallReason, State, Step, TurnStep, apply, next,
};
use vellum_search::{ROLLOUT_TEMPERATURE, RolloutPolicy, Softmax};
use vellum_session::checkpoint::{Checkpoint, start};

pub mod decide;
pub mod generate;
pub mod profile;

pub use decide::{
    MINIATURE, Measured, WORK, Workload, champion, decide, measure_set, reference_threads,
};

/// The decks the pairings are made of, by the keys a start request names them with
/// ([`vellum_cards::decks::named`]).
pub const DECKS: [&str; 8] = [
    "dimir-hogaak",
    "legacy-omni-aluren",
    "legacy-jeskai-control",
    "legacy-deadguy-ale",
    "legacy-eldrazi-aggro",
    "legacy-lands",
    "legacy-badgermole-elves",
    "legacy-doomsday",
];

/// The shared-deck format's deck, by its key.
pub const DANDAN: &str = "forgetful-fish";

/// Every unordered pair of [`DECKS`] by index, `(i, j)` with `i <= j`, in lexicographic order:
/// the mirrors and every two different decks.
pub const PAIRINGS: [(usize, usize); 36] = pairings();

const fn pairings() -> [(usize, usize); 36] {
    let mut out = [(0, 0); 36];
    let (mut i, mut k) = (0, 0);
    while i < DECKS.len() {
        let mut j = i;
        while j < DECKS.len() {
            out[k] = (i, j);
            k += 1;
            j += 1;
        }
        i += 1;
    }
    out
}

/// The Dandân games the generator plays, each giving one position of each kind.
pub const DANDAN_GAMES: u64 = 4;

/// What the files say they are.
pub const FIXTURE: &str = "lucca-champion-decisions/v1";

/// The first turn a position may be cut at: by then each deck has lands and spells out.
pub const FIRST_TURN: u16 = 4;

/// Which decision of its turn a position stops at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The active player's first priority in their precombat main phase with an empty stack.
    Turn,
    /// The first decision of the player who is not active: a response, a block or a priority
    /// at the end of the turn.
    Reply,
}

impl Kind {
    pub const BOTH: [Kind; 2] = [Kind::Turn, Kind::Reply];

    /// Whether `d`, asked in `s`, is a decision of this kind, given it has two candidates.
    fn matches<L: Layout>(self, s: &State<L>, d: &Decision<L>) -> bool {
        let active = s.turn().active();
        match self {
            Kind::Turn => {
                d.kind == DecisionKind::Priority
                    && d.decider == active
                    && s.turn().step() == TurnStep::PrecombatMain
                    && s.stack().is_empty()
            }
            Kind::Reply => d.decider != active,
        }
    }
}

/// One position: the board as a turn began in a game of `seed`, and the kind of decision of
/// that turn it stops at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub seed: u64,
    pub turn: u16,
    pub kind: Kind,
    pub board: Checkpoint,
}

/// A file of the corpus: a pairing's positions, or Dandân's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct File {
    pub fixture: String,
    /// The two deck keys in [`PAIRINGS`] order, or Dandân's one key.
    pub decks: Vec<String>,
    pub positions: Vec<Position>,
}

/// The decision a position stops at, in the layout it was reached in.
pub struct Reached<L: Layout = Small> {
    pub state: State<L>,
    pub decision: Decision<L>,
    /// Who decides.
    pub seat: Seat,
}

/// A reached decision in [`Small`], or in [`Large`] where the game outgrew `Small`, as the
/// app's `Widening` agent goes on in it.
pub enum Reach {
    Small(Box<Reached<Small>>),
    Large(Box<Reached<Large>>),
}

impl Reach {
    pub fn seat(&self) -> Seat {
        match self {
            Reach::Small(r) => r.seat,
            Reach::Large(r) => r.seat,
        }
    }

    /// How many candidates the decision has.
    pub fn candidates(&self) -> usize {
        match self {
            Reach::Small(r) => r.decision.len(),
            Reach::Large(r) => r.decision.len(),
        }
    }

    /// The reached state's position hash, the same in either layout.
    pub fn canonical_hash(&self) -> u64 {
        match self {
            Reach::Small(r) => r.state.canonical_hash(),
            Reach::Large(r) => r.state.canonical_hash(),
        }
    }
}

/// The file name of pairing `p`: the two deck keys in [`PAIRINGS`] order.
pub fn file_name(p: usize) -> String {
    let (i, j) = PAIRINGS[p];
    format!("{}--{}.json", DECKS[i], DECKS[j])
}

/// The seat deck `i` of pairing `p` plays in, which is the active seat of both of its
/// positions: the first seat when `p` is even and the second when it is odd. In a mirror, the
/// first seat, so that the turn's decider is the first seat and the reply's the second.
pub fn first_deck_seat(p: usize) -> Seat {
    let (i, j) = PAIRINGS[p];
    if i == j || p.is_multiple_of(2) {
        Seat::P0
    } else {
        Seat::P1
    }
}

/// The table of pairing `p`, as the app builds a game of those two decks: each seat's main
/// deck and sideboard, deck `i` in [`first_deck_seat`].
///
/// # Panics
///
/// When a deck of [`DECKS`] is unknown or does not build, which the tests rule out.
pub fn table(p: usize) -> GameTable {
    let (i, j) = PAIRINGS[p];
    let deck = |k: usize| named(DECKS[k]).expect("a deck of DECKS");
    let mut seated = [deck(i), deck(j)];
    if first_deck_seat(p) == Seat::P1 {
        seated.swap(0, 1);
    }
    GameTable::with_sideboards(
        Format::CONSTRUCTED,
        &CARDS,
        seated.map(|d| d.list),
        seated.map(|d| d.sideboard),
    )
    .unwrap_or_else(|e| panic!("pairing {}: {e:?}", file_name(p)))
}

/// The Dandân table: one shared library, so the second seat's list is empty.
///
/// # Panics
///
/// When the Dandân deck does not build.
pub fn dandan_table() -> GameTable {
    GameTable::new(Format::SHARED_DECK, &CARDS, [FORGETFUL_FISH, &[]]).expect("the Dandân deck")
}

/// Where the corpus is committed: this crate's `corpus/`.
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus")
}

/// A corpus file's path under a corpus directory: `lucca/<a>--<b>.json` for pairing `p`,
/// `dandan.json` for none.
pub fn path(dir: &Path, p: Option<usize>) -> PathBuf {
    match p {
        Some(p) => dir.join("lucca").join(file_name(p)),
        None => dir.join("dandan.json"),
    }
}

/// A file's text as the generator writes it: pretty JSON with a final newline.
///
/// # Errors
///
/// When serialization fails.
pub fn to_text(file: &File) -> Result<String, String> {
    Ok(serde_json::to_string_pretty(file).map_err(|e| e.to_string())? + "\n")
}

/// The positions of one file with the table they are played on.
pub struct Set {
    /// The pairing, or none for Dandân.
    pub pairing: Option<usize>,
    pub table: GameTable,
    pub file: File,
}

/// The corpus in `dir`: the 36 pairings in [`PAIRINGS`] order, then Dandân.
///
/// # Errors
///
/// When a file is missing, unreadable, or names other decks than its place says.
pub fn load(dir: &Path) -> Result<Vec<Set>, String> {
    (0..PAIRINGS.len())
        .map(Some)
        .chain([None])
        .map(|p| load_one(dir, p))
        .collect()
}

/// One file of the corpus in `dir`: pairing `p`'s, or Dandân's for none.
///
/// # Errors
///
/// As [`load`].
pub fn load_one(dir: &Path, p: Option<usize>) -> Result<Set, String> {
    let path = path(dir, p);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: File = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let decks: Vec<&str> = match p {
        Some(p) => vec![DECKS[PAIRINGS[p].0], DECKS[PAIRINGS[p].1]],
        None => vec![DANDAN],
    };
    if file.fixture != FIXTURE || file.decks != decks {
        return Err(format!(
            "{}: not a {FIXTURE} file of {decks:?}",
            path.display()
        ));
    }
    Ok(Set {
        pairing: p,
        table: p.map_or_else(dandan_table, table),
        file,
    })
}

/// The decision `position` stops at in a game on `t` ([`find`]).
///
/// # Errors
///
/// When the board does not fit the table, or the turn has no decision of the position's kind.
pub fn reach(t: &GameTable, position: &Position) -> Result<Reach, String> {
    find(t, position)?.ok_or_else(|| {
        format!(
            "turn {} of seed {:#x} has no {:?} decision",
            position.turn, position.seed, position.kind
        )
    })
}

/// The first decision of `position`'s kind with at least two candidates in its turn: a new
/// game of its seed arranged as its board stood, played on with the rollout policy's softmax
/// rollouts, seeded by the seed, under the smart stops. Played in [`Small`], or from the start
/// in [`Large`] when the board or the game outgrows `Small`, which plays the same game since
/// a card's place does not depend on the layout. None when the turn or the game ends first.
///
/// # Errors
///
/// When the board does not fit the table in either layout.
pub fn find(t: &GameTable, position: &Position) -> Result<Option<Reach>, String> {
    let policy = RolloutPolicy::new(t);
    if let Ok(s) = start::<Small>(t, &position.board, position.seed)
        && let Some(found) = play_to(t, &policy, s, position)
    {
        return Ok(found.map(|r| Reach::Small(Box::new(r))));
    }
    let s = start::<Large>(t, &position.board, position.seed)?;
    Ok(play_to(t, &policy, s, position)
        .unwrap_or_else(|| panic!("seed {:#x}: Large ran out of a capacity", position.seed))
        .map(|r| Reach::Large(Box::new(r))))
}

/// Plays `s` on to `position`'s decision. The outer None when the layout runs out of a
/// capacity, the inner when the turn or the game ends first.
#[allow(clippy::large_types_passed_by_value)] // The state the game is played on.
#[allow(clippy::option_option)] // Out of capacity, and not found, are different answers.
fn play_to<L: Layout>(
    t: &GameTable,
    policy: &RolloutPolicy,
    mut s: State<L>,
    position: &Position,
) -> Option<Option<Reached<L>>> {
    let mut rng = SplitMix64::new(position.seed);
    let mut x = Scratch::<L>::new();
    let out_of_room = |s: &State<L>| s.outcome() == Some(Outcome::Stalled(StallReason::Capacity));
    loop {
        let step = next(&mut s, t, &mut x, &mut Replay);
        if out_of_room(&s) {
            return None;
        }
        let Step::Decide(d) = step else {
            return Some(None);
        };
        if s.turn().number() > position.turn {
            return Some(None);
        }
        if d.len() >= 2 && position.kind.matches(&s, &d) {
            return Some(Some(Reached {
                state: s,
                seat: d.decider,
                decision: d,
            }));
        }
        let mut soft = Softmax {
            rng: &mut rng,
            temperature: ROLLOUT_TEMPERATURE,
        };
        let c = policy.choose_soft(t, Observation::new(&s, d.decider), &d, &mut soft);
        apply(&mut s, t, &mut x, &mut Replay, c);
        if out_of_room(&s) {
            return None;
        }
    }
}

#[cfg(test)]
mod tests;
