//! The ladder's start positions: balanced mid-game boards that take
//! the openings' luck out of a match's variance.
//!
//! - `vellum_cli positions build [--games N] [--seed N] [--work 3M] [--deck KEY] [--out DIR]`
//!   plays N seeded games of the champion ([`DEEP_SEARCHER`]) against itself at `--work`, each
//!   on the test deck pairing of its seed unless `--deck` names a deck both seats play, and
//!   cuts each as
//!   turns 3 to 8 begin, before the draw: the board as a save's turn-start checkpoint keeps it
//!   ([`Checkpoint`]). A cut is kept only where nothing lasts past the turn's beginning off the
//!   board ([`clean`]), and only where the
//!   champion's own estimate from each seat, a search at `--work`, lies within 0.45 to 0.55 for
//!   the seat to move. Each kept position is a file `<game>-t<turn>.json` under `--out`, by
//!   default `$VELLUM_CACHE/ladder/positions`, with its source seed, its two decks' keys, the
//!   turn and both estimates. A
//!   fixed seed rebuilds the same set, whose hash the build prints.
//! - `vellum_cli positions sample [--count N] DIR` prints N positions, spread over the set, as
//!   transcripts, for a human to read.
//!
//! A game starts from a position as a rebuilt save does ([`start`]): a new game of its seed,
//! arranged as the board stood just before the turn began, the library cards no player knows
//! shuffled by the seed. So the turn begins again, untap, upkeep and draw, as it did. A library
//! card some player knows (a mulligan's bottom card, a scry's top one) stays where it was and
//! known to them, so the reshuffle makes nothing either player knows false: most cuts hold one,
//! since a London mulligan's bottom card stays known to its owner.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use serde::{Deserialize, Serialize};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{
    Choice, GameTable, Layout, Replay, Scratch, Small, State, Step, apply, next, next_in_step,
    observe, view,
};
use vellum_search::{Agent, AgentDecision, DEEP_SEARCHER, LongSearch, Settings, Widening};
use vellum_session::checkpoint::{Checkpoint, clean, start};

use crate::Catalog;
use crate::game::{game_table, keyed_table, parse_work, removed_deck, seat_seeds};
use crate::ladder::games_at_once;
use crate::match_log::game::Start;
use crate::match_log::{cache, files};
use crate::tournament::game_seed;
use crate::transcript::Transcript;

/// The turns cut, as each begins.
const TURNS: std::ops::RangeInclusive<u16> = 3..=8;

/// The champion's estimates a position is kept within, for the seat to move.
const BAND: [f64; 2] = [0.45, 0.55];

/// Turns past the cut a scoring search may wait for each seat's first real decision.
const SCORE_TURNS: u16 = 2;

const USAGE: &str = "usage: vellum_cli positions build [--games N] [--seed N] [--work 3M] \
                     [--deck KEY] [--out DIR]\n       vellum_cli positions sample [--count N] DIR";

/// A start position, as its file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// The seed of the game it was cut from, and the turn that was beginning.
    pub seed: u64,
    /// The keys of the decks the game's two seats played (`decks::named`, or a fixture's deck
    /// name), from which its table is rebuilt ([`crate::game::keyed_table`]).
    pub decks: [String; 2],
    pub turn: u16,
    /// The champion's estimate of its chances from each seat, by seat.
    pub estimates: [f64; 2],
    /// The board just before the turn began.
    pub board: Checkpoint,
}

/// How a set is built.
#[derive(Clone, Debug)]
pub struct Build {
    pub games: u32,
    pub seed: u64,
    /// The deck both seats play, by a fixture's deck name ([`crate::game::table`]); none to
    /// play each game on the test deck pairing of its seed.
    pub deck: Option<String>,
    /// The champion's settings, on one thread: games run one to a core.
    pub settings: Settings,
    pub band: [f64; 2],
}

/// What a build found.
#[derive(Debug, Default)]
pub struct Built {
    /// The kept positions by file name, in order.
    pub positions: Vec<(String, Position)>,
    /// Turn starts seen in the cut turns, those clean enough to reshuffle, and those scored
    /// (both seats searched before the scoring gave up).
    pub cuts: u32,
    pub clean: u32,
    pub scored: u32,
}

pub fn main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    match args {
        [command, rest @ ..] if command == "build" => build_main(catalog, rest),
        [command, rest @ ..] if command == "sample" => sample_main(catalog, rest),
        _ => Err(USAGE.to_owned()),
    }
}

fn build_main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    let mut b = Build {
        games: 250,
        seed: 0,
        deck: None,
        settings: Settings {
            family: DEEP_SEARCHER,
            work: 3_000_000,
            threads: 1,
            miniature: None,
        },
        band: BAND,
    };
    let mut out = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))?;
        match arg.as_str() {
            "--games" => b.games = crate::number(arg, value)?,
            "--seed" => b.seed = crate::number(arg, value)?,
            "--deck" => b.deck = Some(value.clone()),
            "--work" => {
                b.settings.work =
                    parse_work(value).ok_or_else(|| format!("--work: no budget {value:?}"))?;
            }
            "--out" => out = Some(PathBuf::from(value)),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let out = out.unwrap_or_else(default_dir);
    if holds_files(&out) {
        return Err(format!(
            "{} is not empty: pass another --out",
            out.display()
        ));
    }
    let built = build(catalog, &b, |done| {
        eprintln!("game {done} of {} cut", b.games);
    })?;
    write(&out, &built.positions)?;
    println!(
        "{} games: {} turn starts cut, {} clean, {} scored, {} kept in [{}, {}]; set {:016x} in {}",
        b.games,
        built.cuts,
        built.clean,
        built.scored,
        built.positions.len(),
        b.band[0],
        b.band[1],
        hash(&built.positions)?,
        out.display()
    );
    Ok(())
}

fn sample_main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    let (count, dir) = match args {
        [flag, n, dir] if flag == "--count" => (crate::number(flag, n)?, dir),
        [dir] => (10, dir),
        _ => return Err(USAGE.to_owned()),
    };
    print!("{}", sample(catalog, Path::new(dir), count)?);
    Ok(())
}

/// Whether `dir` holds anything but empty directories, so a tree of empty directories (such as a
/// freshly made output directory) can be built into.
fn holds_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            !path.is_dir() || holds_files(&path)
        })
    })
}

/// Where a set lives unless told otherwise.
pub fn default_dir() -> PathBuf {
    cache().join("ladder").join("positions")
}

/// Builds a set, calling `progress` with the games cut so far as each finishes.
pub fn build(
    catalog: &'static Catalog,
    b: &Build,
    progress: impl Fn(u32) + Sync,
) -> Result<Built, String> {
    if let Some(deck) = &b.deck {
        // A deck that is no deck is refused before any game is played.
        crate::game::table(catalog, deck)?;
    }
    let next_game = AtomicU32::new(0);
    let done = AtomicU32::new(0);
    let found: Mutex<Vec<(u32, Result<GameCuts, String>)>> = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..games_at_once().min(b.games as usize) {
            crate::workers::spawn(scope, || {
                loop {
                    let g = next_game.fetch_add(1, Ordering::Relaxed);
                    if g >= b.games {
                        break;
                    }
                    let cut = cut_game(catalog, b, g);
                    found.lock().unwrap().push((g, cut));
                    progress(done.fetch_add(1, Ordering::Relaxed) + 1);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort_by_key(|(g, _)| *g);
    let mut built = Built::default();
    for (_, cuts) in found {
        let cuts = cuts?;
        built.cuts += cuts.cuts;
        built.clean += cuts.clean;
        built.scored += cuts.scored;
        built.positions.extend(cuts.kept);
    }
    Ok(built)
}

/// One game's cuts.
struct GameCuts {
    cuts: u32,
    clean: u32,
    scored: u32,
    kept: Vec<(String, Position)>,
}

/// Plays game `g` of a build to the end of the cut turns, cutting and scoring as each begins.
fn cut_game(catalog: &'static Catalog, b: &Build, g: u32) -> Result<GameCuts, String> {
    let seed = game_seed(b.seed, 0, g);
    let (decks, t) = game_table(catalog, b.deck.as_deref(), seed)?;
    match Start::deal(&t, seed)? {
        Start::Small(s) => cut_in(&t, b, g, seed, &decks, *s),
        Start::Large(s) => cut_in(&t, b, g, seed, &decks, *s),
    }
}

/// The searching agent a build plays and scores with, from `seed`: one that plays on in
/// `Large` as it would in `Small`.
type Searcher = Widening<LongSearch<Small>>;

/// Plays game `g` of a build, dealt as `s` in its layout, as [`cut_game`] does.
#[allow(clippy::large_types_passed_by_value)] // The state the game is played on.
fn cut_in<L: Layout>(
    t: &GameTable,
    b: &Build,
    g: u32,
    seed: u64,
    decks: &[String; 2],
    mut s: State<L>,
) -> Result<GameCuts, String>
where
    Searcher: Agent<L>,
{
    // Its estimates are one a seat of two.
    crate::game::only_two_seats(t)?;
    let seeds = seat_seeds(seed);
    let mut agents = seeds.map(|s| Widening::new(LongSearch::<Small>::new(t, b.settings, s)));
    let mut asked = [AgentDecision(0); 2];
    let mut x = Scratch::<L>::new();
    let mut at = s.step_position();
    let mut out = GameCuts {
        cuts: 0,
        clean: 0,
        scored: 0,
        kept: Vec::new(),
    };
    loop {
        match next_in_step(&mut s, t, &mut x, &mut Replay, at) {
            None => {
                let turn = s.turn();
                // A turn is seen as its upkeep begins, as a save's checkpoint is taken.
                if turn.number() != at.turn && TURNS.contains(&turn.number()) {
                    out.cuts += 1;
                    let board = Checkpoint::of(t, &s);
                    if clean(&board) {
                        out.clean += 1;
                        let score_seed =
                            SplitMix64::new(seed ^ u64::from(turn.number())).next_u64();
                        let mut position = Position {
                            seed,
                            decks: decks.clone(),
                            turn: turn.number(),
                            estimates: [0.0; 2],
                            board,
                        };
                        if let Some(estimates) =
                            estimates::<L>(t, &position, score_seed, b.settings)?
                        {
                            out.scored += 1;
                            position.estimates = estimates;
                            let active = usize::from(position.board.active);
                            let for_active = [estimates[active], 1.0 - estimates[1 - active]];
                            if for_active.iter().all(|&e| b.band[0] <= e && e <= b.band[1]) {
                                out.kept
                                    .push((format!("g{g:04}-t{}.json", turn.number()), position));
                            }
                        }
                    }
                }
                if turn.number() > *TURNS.end() {
                    break;
                }
                at = s.step_position();
            }
            Some(Step::Over(_)) => break,
            Some(Step::Decide(d)) => {
                let i = d.decider.index();
                let c = Agent::<L>::choose(
                    &mut agents[i],
                    observe(&s, t, &mut x, d.decider),
                    &d,
                    asked[i].take(),
                );
                apply(&mut s, t, &mut x, &mut Replay, c);
            }
        }
    }
    Ok(out)
}

/// The champion's estimate of `position` from each seat: the mean of the choice of its search
/// at each seat's first decision with more than one candidate, played on from the position
/// with the libraries shuffled by `seed`. None if a seat has no such decision within
/// [`SCORE_TURNS`] turns. The position is played on in layout `L`, its game's.
fn estimates<L: Layout>(
    t: &GameTable,
    position: &Position,
    seed: u64,
    settings: Settings,
) -> Result<Option<[f64; 2]>, String>
where
    Searcher: Agent<L>,
{
    let mut s = start::<L>(t, &position.board, seed)?;
    let mut x = Scratch::<L>::new();
    let mut searches =
        seat_seeds(seed).map(|s| Widening::new(LongSearch::<Small>::new(t, settings, s)));
    let mut found: [Option<f64>; 2] = [None; 2];
    let mut asked = [AgentDecision(0); 2];
    while s.turn().number() <= position.turn + SCORE_TURNS {
        let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) else {
            return Ok(None);
        };
        let seat = d.decider.index();
        let c = Agent::<L>::choose(
            &mut searches[seat],
            observe(&s, t, &mut x, d.decider),
            &d,
            asked[seat].take(),
        );
        if found[seat].is_none()
            && d.len() > 1
            && let Some(search) = Agent::<L>::last_search(&searches[seat])
        {
            found[seat] = search.means.get(usize::from(c.index())).copied().flatten();
        }
        if let [Some(a), Some(b)] = found {
            return Ok(Some([a, b]));
        }
        apply(&mut s, t, &mut x, &mut Replay, c);
    }
    Ok(None)
}

/// Writes a set's positions into `dir`.
pub fn write(dir: &Path, positions: &[(String, Position)]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, p) in positions {
        let json = serde_json::to_string_pretty(p).map_err(|e| e.to_string())? + "\n";
        files::write_whole(&dir.join(name), json.as_bytes())?;
    }
    Ok(())
}

/// The positions of the set in `dir`, by file name, in order.
pub fn load(dir: &Path) -> Result<Vec<(String, Position)>, String> {
    let at = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(at)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()
        .map_err(at)?;
    names.retain(|n| Path::new(n).extension().is_some_and(|e| e == "json"));
    names.sort();
    if names.is_empty() {
        return Err(format!("{} holds no positions", dir.display()));
    }
    names
        .into_iter()
        .map(|name| {
            let path = dir.join(&name);
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let at = |e: serde_json::Error| format!("{}: {e}", path.display());
            let value: serde_json::Value = serde_json::from_str(&text).map_err(at)?;
            if value.get("decks").is_none() {
                return Err(removed_deck(&path));
            }
            Ok((name, serde_json::from_value(value).map_err(at)?))
        })
        .collect()
}

/// A hash of a set's files, FNV-1a over names and contents in order.
pub fn hash(positions: &[(String, Position)]) -> Result<u64, String> {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (name, p) in positions {
        let json = serde_json::to_string(p).map_err(|e| e.to_string())?;
        for byte in name.bytes().chain(json.bytes()) {
            h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    Ok(h)
}

/// `count` positions of the set in `dir`, spread evenly over it, as transcripts: each board as
/// its turn begins and the first decision greedy answers there.
pub fn sample(catalog: &'static Catalog, dir: &Path, count: usize) -> Result<String, String> {
    let set = load(dir)?;
    let step = (set.len() as f64 / count.max(1) as f64).max(1.0);
    let mut out = String::new();
    for k in 0..count.min(set.len()) {
        let (name, p) = &set[(k as f64 * step) as usize];
        let _ = writeln!(
            out,
            "== {name}: game seed {}, {} against {}, turn {}, player {} active; estimates {:.3} \
             (player 0), {:.3} (player 1)",
            p.seed, p.decks[0], p.decks[1], p.turn, p.board.active, p.estimates[0], p.estimates[1]
        );
        let t = keyed_table(catalog, &p.decks)?;
        let first = match Start::at(&t, &p.board, p.seed)? {
            Start::Small(s) => first_decision(&t, *s, p.seed)?,
            Start::Large(s) => first_decision(&t, *s, p.seed)?,
        };
        match first {
            Some(text) => out.push_str(&text),
            None => out.push_str("(the game ends before a decision)\n"),
        }
        out.push('\n');
    }
    Ok(out)
}

/// The transcript of the first decision of a game from `s`, game `seed`, as greedy answers
/// it; none if the game ends before one.
#[allow(clippy::large_types_passed_by_value)] // The state the game is played on.
fn first_decision<L: Layout>(
    t: &GameTable,
    mut s: State<L>,
    seed: u64,
) -> Result<Option<String>, String>
where
    dyn vellum_search::GameAgent + Send: Agent<L>,
{
    let mut x = Scratch::<L>::recording();
    let Step::Decide(d) = next(&mut s, t, &mut x, &mut Replay) else {
        return Ok(None);
    };
    let info = vellum_search::agent("greedy").ok_or("no greedy agent")?;
    let mut greedy = (info.new)(t, seed, vellum_search::Budget::DEFAULT);
    let c: Choice = Agent::<L>::choose(
        &mut *greedy,
        observe(&s, t, &mut x, d.decider),
        &d,
        AgentDecision(0),
    );
    let happened: Vec<_> = x.events.drain().collect();
    let mut transcript = Transcript::new(["player 0", "player 1"]);
    transcript.decision(t, view(&s, t, &mut x), &d, c, &happened);
    Ok(Some(transcript.text().to_owned()))
}
