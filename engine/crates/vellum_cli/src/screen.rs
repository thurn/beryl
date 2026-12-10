//! `vellum_cli screen <challenger> <match-dir> [--vs NAME] [--recheck N] [--work 3M] [--games N]`
//! (`just screen`): a cheap estimate of what a challenger that changes few moves costs, from
//! the champion's last match, before the hours of its own.
//!
//! - **Replay.** Each game of the match directory replays through its log
//!   (`anchor_replay`'s [`games`], [`start`] and [`log`]). The challenger, built from the
//!   champion's own seed in that game, is asked every one of the champion's decisions and the
//!   logged answer is applied, so it plays the champion's game as the champion did. A
//!   challenger identical to the champion answers every decision as the log does. Every log
//!   is first replayed alone, so a directory a rules change has left behind is refused before
//!   any search, and the first game to fail stops the rest.
//! - **The champion's games.** Any match the champion played will do. Without a recent one,
//!   `just ladder <champion> --vs <champion> --cap 20 --out $VELLUM_CACHE/ladder/champion-<date>`
//!   plays one; each pair's two games are then the same game, so the screen, asking the
//!   champion's seat in the first and the other seat in the second, covers both seats of ten
//!   deals.
//! - **Differences.** At each of the champion's searched decisions the two answers are
//!   compared. Where they differ, the challenger is rebuilt fresh at its next decision: its
//!   trees had grown under its own answer, not the one applied. Until the champion next plants
//!   fresh trees (a search that kept none, or a decision it did not search), the champion's
//!   searches grow trees the rebuilt challenger never had, so those decisions are asked but not
//!   compared: one difference counts once.
//! - **Rechecks.** Up to N of the differing decisions, spread over the games, are searched again
//!   from a fresh seed with the whole proxy budget spent on the two answers
//!   ([`duel`], `LongSearch::duel`). As in `anchor-replay --recheck`, the lead comes from fresh
//!   trees or paired rollouts according to the family used for the recheck.
//! - **Report.** Differing decisions a game, by kind, and the cost a game: differences a game
//!   times the mean lead lost, with its standard error. A cost beyond [`COST_NOTED`] a game is
//!   written beside the match's result in the rung's bead; it stops nothing.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use vellum_engine::{
    Choice, DecisionKind, GameTable, Replay, Scratch, Small, State, apply, observe,
};
use vellum_search::{
    Agent, AgentDecision, Budget, DEEP_SEARCHER, GameAgent, LongSearch, Settings, Widening,
};

use crate::Catalog;
use crate::anchor_replay::{
    GameLine, Held, Snapshot, fits, games, log, logged_decision, mean_and_error, start,
};
use crate::game::{keyed_table, parse_work, saved_table, seat_seeds};
use crate::ladder::{games_at_once, resolve};
use crate::match_log::game::{Line, Start};

/// A cost a game beyond which the screen's result is written beside the match's (§4.2).
pub const COST_NOTED: f64 = 0.03;

const USAGE: &str = "usage: vellum_cli screen <challenger> <match-dir> [--vs NAME] \
                     [--recheck N] [--work 3M] [--games N]";

/// Builds the challenger for a game from `seed`, as it stands before its own decision `from`.
pub type Build<'a> =
    dyn Fn(&GameTable, u64, AgentDecision) -> Result<Box<dyn GameAgent>, String> + Sync + 'a;

/// One of the champion's searched decisions the challenger answered otherwise.
pub struct Differ {
    pub game: String,
    /// The keys of the decks the game was played with, from which its table is rebuilt.
    pub decks: [String; 2],
    /// The decision and its state, in the layout the game was played in.
    pub board: Snapshot,
    pub champion: Choice,
    pub challenger: Choice,
}

/// What the replays found.
#[derive(Default)]
pub struct Screened {
    pub games: u32,
    /// The champion's searched decisions, and those compared.
    pub searched: u32,
    pub compared: u32,
    pub differs: Vec<Differ>,
}

/// One game's part.
struct GameScreen {
    searched: u32,
    compared: u32,
    differs: Vec<Differ>,
}

/// Replays game `g` of the match in `dir`, asking the challenger `build` makes each of
/// `champion`'s decisions, until the game ends or `stop` is set.
fn screen_game(
    dir: &Path,
    t: &GameTable,
    g: &GameLine,
    champion: &str,
    build: &Build<'_>,
    stop: &AtomicBool,
) -> Result<GameScreen, String> {
    match start(dir, t, g)? {
        Start::Small(s) => screen_in(dir, t, g, *s, champion, build, stop),
        Start::Large(s) => screen_in(dir, t, g, *s, champion, build, stop),
    }
}

/// [`screen_game`] in the layout of `s`, the game's start.
#[allow(clippy::large_types_passed_by_value)] // The state the game is stepped on.
fn screen_in<L: Held>(
    dir: &Path,
    t: &GameTable,
    g: &GameLine,
    mut s: State<L>,
    champion: &str,
    build: &Build<'_>,
    stop: &AtomicBool,
) -> Result<GameScreen, String>
where
    dyn GameAgent: Agent<L>,
{
    let seat = g
        .seat_of(champion)
        .ok_or_else(|| format!("{}: {champion} did not play it", g.game))?;
    let seed = seat_seeds(g.seed)[usize::from(seat)];
    let mut agent = build(t, seed, AgentDecision(0))?;
    let mut asked = AgentDecision(0);
    let mut synced = true;
    let mut x = Scratch::new();
    let mut out = GameScreen {
        searched: 0,
        compared: 0,
        differs: Vec::new(),
    };
    for line in log::<Line>(dir, g)? {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let d = logged_decision(&mut s, t, &mut x, g, line.seat, line.choice)?;
        let logged = Choice(line.choice);
        if line.seat == seat {
            // The champion's search kept no trees here: the rebuilt challenger stands as it does.
            if line
                .search
                .as_ref()
                .is_none_or(|search| search.chain == search.decision)
            {
                synced = true;
            }
            let answer = agent.choose(observe(&s, t, &mut x, d.decider), &d, asked);
            asked = asked.next();
            if line.search.is_some() {
                out.searched += 1;
                if synced {
                    out.compared += 1;
                }
            }
            if answer != logged {
                if synced && line.search.is_some() {
                    out.differs.push(Differ {
                        game: g.game.clone(),
                        decks: g.decks.clone().expect("a screened game names its decks"),
                        board: L::hold(&s, &d),
                        champion: logged,
                        challenger: answer,
                    });
                }
                agent = build(t, seed, asked)?;
                synced = false;
            }
        }
        apply(&mut s, t, &mut x, &mut Replay, logged);
    }
    Ok(out)
}

/// Replays the first `limit` games of the match in `dir` (all without one), the challenger
/// `build` makes asked each of `champion`'s decisions, [`games_at_once`] games at a time.
///
/// Every game's log is first replayed alone ([`fits`]), so a directory a rules change has
/// left behind is refused in seconds, naming its first game that no longer fits, before any
/// search. The first game to fail during the screen stops the rest.
pub fn screen(
    catalog: &'static Catalog,
    dir: &Path,
    champion: &str,
    build: &Build<'_>,
    limit: Option<usize>,
) -> Result<Screened, String> {
    let mut all = games(dir)?;
    all.retain(|g| g.seat_of(champion).is_some());
    if let Some(n) = limit {
        all.truncate(n);
    }
    let games_file = dir.join("games.jsonl");
    let mut tables = Vec::with_capacity(all.len());
    for g in &all {
        tables.push(saved_table(catalog, &games_file, g.decks.as_ref())?);
    }
    for (g, t) in all.iter().zip(&tables) {
        fits(dir, t, g).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let stop = AtomicBool::new(false);
    let next_game = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, Result<GameScreen, String>)>> = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..games_at_once().min(all.len()) {
            crate::workers::spawn(scope, || {
                loop {
                    let i = next_game.fetch_add(1, Ordering::Relaxed);
                    let Some(g) = all.get(i) else { break };
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let done = screen_game(dir, &tables[i], g, champion, build, &stop);
                    if done.is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    let mut found = found.lock().unwrap();
                    found.push((i, done));
                    crate::progress::report(&format!(
                        "screened {} of {} games",
                        found.len(),
                        all.len()
                    ));
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    // In game order, so the rechecks spread over the games the same way every time.
    found.sort_by_key(|f| f.0);
    let mut out = Screened {
        games: u32::try_from(all.len()).unwrap_or(u32::MAX),
        ..Screened::default()
    };
    for (_, game) in found {
        let game = game?;
        out.searched += game.searched;
        out.compared += game.compared;
        out.differs.extend(game.differs);
    }
    Ok(out)
}

/// The challenger's lead over the champion's choice at `n` of the differing decisions, spread
/// evenly over them, each dueled from a fresh seed with `settings`.
pub fn recheck(
    catalog: &'static Catalog,
    differs: &[Differ],
    settings: Settings,
    n: usize,
) -> Vec<(usize, f64, f64)> {
    if n == 0 || differs.is_empty() {
        return Vec::new();
    }
    let step = (differs.len() as f64 / n as f64).max(1.0);
    (0..n.min(differs.len()))
        .map(|k| (k as f64 * step) as usize)
        .map(|i| {
            let d = &differs[i];
            let t = keyed_table(catalog, &d.decks).expect("the screened game's decks");
            let check = d.board.duel(
                &t,
                settings,
                0x5C4E_E400 ^ i as u64,
                d.challenger,
                d.champion,
            );
            let line = format!(
                "rechecked {} ({}): lead {:+.4} ± {:.4}",
                i, d.game, check.lead, check.error
            );
            crate::progress::report(&line);
            eprintln!("{line}");
            (i, check.lead, check.error)
        })
        .collect()
}

/// The report: differences a game by kind and the cost a game.
pub fn report(
    challenger: &str,
    champion: &str,
    s: &Screened,
    fresh: &[(usize, f64, f64)],
) -> String {
    let games = f64::from(s.games.max(1));
    let per_game = s.differs.len() as f64 / games;
    let mut out = format!(
        "{challenger} over {champion}'s games: {} games, {} searched decisions, {} compared, \
         {} differ ({per_game:.2} a game)\n",
        s.games,
        s.searched,
        s.compared,
        s.differs.len()
    );
    let mut kinds: BTreeMap<String, (usize, Vec<f64>)> = BTreeMap::new();
    for (i, d) in s.differs.iter().enumerate() {
        let k: DecisionKind = d.board.kind();
        let entry = kinds.entry(format!("{k:?}")).or_default();
        entry.0 += 1;
        entry
            .1
            .extend(fresh.iter().filter(|f| f.0 == i).map(|f| f.1));
    }
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (kind, (n, leads)) in kinds {
        let fresh = if leads.is_empty() {
            String::new()
        } else {
            let (mean, error) = mean_and_error(&leads);
            format!("  lead {mean:+.4} ± {error:.4} over {}", leads.len())
        };
        let _ = writeln!(out, "  {kind}: {n} ({:.2} a game){fresh}", n as f64 / games);
    }
    if fresh.is_empty() {
        let _ = writeln!(out, "cost a game: not rechecked");
    } else {
        let leads: Vec<f64> = fresh.iter().map(|f| f.1).collect();
        let (mean, error) = mean_and_error(&leads);
        let cost = -per_game * mean;
        let _ = writeln!(
            out,
            "cost a game: {cost:+.4} ± {:.4} ({} rechecked){}",
            per_game * error,
            fresh.len(),
            if cost > COST_NOTED {
                format!("; beyond {COST_NOTED}: note it beside the match's result")
            } else {
                String::new()
            }
        );
    }
    out
}

/// The challenger `name` names, for the screen: a long-think entrant, rebuilt as it stands
/// before a decision ([`LongSearch::resumed`]) on one thread, or a registered agent.
pub fn builder(name: &str) -> Result<Box<Build<'static>>, String> {
    if let Some(info) = vellum_search::find_agent(name)? {
        let budget = Budget {
            parallel: false,
            ..Budget::DEFAULT
        };
        return Ok(Box::new(move |t, seed, _| Ok((info.new)(t, seed, budget))));
    }
    let settings = entrant_settings(name)?;
    Ok(Box::new(move |t, seed, from| {
        Ok(Box::new(Widening::new(LongSearch::<Small>::resumed(
            t, settings, seed, from,
        ))) as Box<dyn GameAgent>)
    }))
}

/// The settings of the long-think entrant `name` (`family@budget`), on one thread.
fn entrant_settings(name: &str) -> Result<Settings, String> {
    let (family, work) = name
        .rsplit_once('@')
        .ok_or_else(|| format!("{name:?} is no long-think entrant (family@budget)"))?;
    Ok(Settings {
        family: family.parse()?,
        work: parse_work(work).ok_or_else(|| format!("{name:?}: no budget {work:?}"))?,
        threads: 1,
        miniature: None,
    })
}

/// The champion the match in `dir` played, as its `match.json` names it.
fn match_champion(dir: &Path) -> Result<String, String> {
    let path = dir.join("match.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    json.get("champion")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{}: no champion", path.display()))
}

pub fn main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    let mut positional: Vec<String> = Vec::new();
    let mut champion = None;
    let mut recheck_n = 20;
    let mut work = 3_000_000;
    let mut limit = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--vs" => champion = Some(value()?),
            "--recheck" => recheck_n = crate::number(arg, &value()?)?,
            "--games" => limit = Some(crate::number(arg, &value()?)?),
            "--work" => {
                let v = value()?;
                work = parse_work(&v).ok_or_else(|| format!("--work: no budget {v:?}"))?;
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag}\n{USAGE}")),
            other => positional.push(other.to_owned()),
        }
    }
    let [challenger, dir] = positional.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let dir = PathBuf::from(dir);
    let challenger = resolve(challenger, work)?;
    let champion = match champion {
        Some(name) => resolve(&name, work)?,
        None => match_champion(&dir)?,
    };
    let build = builder(&challenger)?;
    let screened = screen(catalog, &dir, &champion, build.as_ref(), limit)?;
    // The duels judge with the champion's search, or the Deep Searcher's for a champion that
    // does not search as a long-think entrant, at the proxy budget on the granted cores.
    let judge = entrant_settings(&champion).map_or(DEEP_SEARCHER, |s| s.family);
    let threads = u32::try_from(crate::workers::cores()).unwrap_or(u32::MAX);
    let settings = Settings {
        family: judge,
        work,
        threads,
        miniature: None,
    };
    let fresh = recheck(catalog, &screened.differs, settings, recheck_n);
    print!("{}", report(&challenger, &champion, &screened, &fresh));
    Ok(())
}
