//! `vellum_cli anchor-replay <run-dir> <entrant> [--examples N]`: what anchoring a long-think
//! entrant to greedy's answer (`vellum_search::Options::anchor`) would have
//! changed in a run's games, from their logs alone, searching nothing. Each game replays from
//! its seed through its logged answers; at each of the entrant's searched decisions, greedy's
//! answer is set beside the search's root visits and means. For each margin it reports how
//! often the anchor would have played greedy's answer instead and what the search itself
//! estimates that costs: the sum, over those decisions, of its choice's mean less greedy's.
//!
//! Where a logged paired check compares the same two moves, use its lead and error. Otherwise
//! estimate the noise from the visits in each candidate's pooled tree results.
//!
//! That estimate of the cost is biased upward: the search's choice is the candidate it
//! visited most, which leads greedy's answer even where the two are worth the same. With
//! `--recheck N`, N of the decisions switched are searched again from a fresh seed at the
//! entrant's budget, the whole of it split between the two candidates
//! (`LongSearch::duel`), and the cost is estimated again from those leads, which carry no
//! such bias.
//!
//! With `--guarded`, only the decisions an anchored search guards (`vellum_search::guarded`)
//! count; without it, every decision where greedy's answer differs. The baseline here is
//! always greedy, including when counting every decision for an `anchor+expert` entrant.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Large, Layout, Replay, Scratch, Small, State, Step,
    apply, next, observe,
};
use vellum_search::{
    ANCHOR_ERRORS, Family, LongSearch, PAIRED_ERRORS, RolloutPolicy, Settings, guarded,
};

use crate::Catalog;
use crate::game::parse_work;
use crate::match_log::AnchorRecord;
use crate::match_log::game::Start;
use crate::positions::Position;
use crate::transcript::Transcript;

/// The margins reported, in mean reward.
const MARGINS: [f64; 5] = [0.0, 0.005, 0.01, 0.02, 0.04];

/// The most the anchor may cost a game, by the search's own estimate, at the margin
/// recommended.
const COST_MAX: f64 = 0.01;

/// The fields of a `games.jsonl` line this reads.
#[derive(Clone, Debug, Deserialize)]
pub struct GameLine {
    pub game: String,
    pub a: String,
    pub b: String,
    pub seed: u64,
    /// The keys of the decks its two seats played; none in a run made before games played the
    /// test decks.
    #[serde(default)]
    pub decks: Option<[String; 2]>,
    /// The seat of `a`.
    pub seat: u8,
    pub outcome: String,
    /// The ladder position it started from, under the run's `positions/`.
    #[serde(default)]
    pub position: Option<String>,
}

impl GameLine {
    /// The seat `entrant` played, if it played this game.
    pub fn seat_of(&self, entrant: &str) -> Option<u8> {
        if self.a == entrant {
            Some(self.seat)
        } else if self.b == entrant {
            Some(1 - self.seat)
        } else {
            None
        }
    }
}

/// The finished games of the run or match in `dir`, crashed ones left out, sorted by game id so
/// replay order does not depend on parallel completion order or crash resumption.
pub fn games(dir: &Path) -> Result<Vec<GameLine>, String> {
    let path = dir.join("games.jsonl");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut games = Vec::new();
    for g in text.lines().map(serde_json::from_str::<GameLine>) {
        let g = g.map_err(|e| format!("{}: {e}", path.display()))?;
        if g.outcome != "crashed" {
            games.push(g);
        }
    }
    games.sort_by(|a, b| a.game.cmp(&b.game));
    Ok(games)
}

/// The state game `g` of the run in `dir` started from: its seed's shuffle, or its ladder
/// position, in the layout the game was played in ([`Start`]).
pub fn start(dir: &Path, t: &GameTable, g: &GameLine) -> Result<Start, String> {
    match &g.position {
        Some(name) => {
            let path = dir.join("positions").join(name);
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let p: Position =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            Start::at(t, &p.board, g.seed)
        }
        None => Start::deal(t, g.seed),
    }
}

/// The lines of game `g`'s log in `dir`, as `T` reads them.
pub fn log<T: DeserializeOwned>(dir: &Path, g: &GameLine) -> Result<Vec<T>, String> {
    let path = dir.join("logs").join(format!("{}.jsonl", g.game));
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.lines()
        .map(|l| serde_json::from_str(l).map_err(|e| format!("{}: {e}", path.display())))
        .collect()
}

/// The next decision of game `g` in `s`, which its log line by `seat` answering `choice` must
/// fit: an error when the game ended before its log, or when another seat is to move or the
/// decision offers no such choice, as after a rules change the log predates.
pub fn logged_decision<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    g: &GameLine,
    seat: u8,
    choice: u16,
) -> Result<Decision<L>, String> {
    let Step::Decide(d) = next(s, t, x, &mut Replay) else {
        return Err(format!("{}: the game ended before its log", g.game));
    };
    if d.player.index() != usize::from(seat) || usize::from(choice) >= d.len() {
        return Err(format!("{}: the log no longer fits the game", g.game));
    }
    Ok(d)
}

/// Whether game `g`'s log in `dir` still replays, its logged choices applied and no agent
/// asked: milliseconds, where a search over a stale log fails only hours in.
pub fn fits(dir: &Path, t: &GameTable, g: &GameLine) -> Result<(), String> {
    match start(dir, t, g)? {
        Start::Small(s) => fits_in(dir, t, g, *s),
        Start::Large(s) => fits_in(dir, t, g, *s),
    }
}

/// [`fits`] in the layout of `s`, game `g`'s start.
#[allow(clippy::large_types_passed_by_value)] // The state the game is stepped on.
fn fits_in<L: Layout>(
    dir: &Path,
    t: &GameTable,
    g: &GameLine,
    mut s: State<L>,
) -> Result<(), String> {
    let mut x = Scratch::new();
    for line in log::<LogLine>(dir, g)? {
        logged_decision(&mut s, t, &mut x, g, line.seat, line.choice)?;
        apply(&mut s, t, &mut x, &mut Replay, Choice(line.choice));
    }
    Ok(())
}

/// A fresh duel of candidates `a` and `b` at decision `d` of `s`, the whole budget of
/// `settings` spent comparing them (`LongSearch::duel`), from `seed`: `a`'s lead over `b`
/// without the bias of a lead the search chose.
pub fn duel<L: Layout>(
    t: &GameTable,
    settings: Settings,
    seed: u64,
    s: &State<L>,
    d: &Decision<L>,
    a: Choice,
    b: Choice,
) -> vellum_search::AnchorCheck {
    let mut x = Scratch::new();
    let search = LongSearch::<L>::new(t, settings, seed);
    search.duel(observe(s, t, &mut x, d.decider), d, a, b)
}

/// A layout a saved game can be played in, which can keep a decision of it ([`Snapshot`]).
pub trait Held: Layout {
    fn hold(s: &State<Self>, d: &Decision<Self>) -> Snapshot;
}

impl Held for Small {
    fn hold(s: &State<Self>, d: &Decision<Self>) -> Snapshot {
        Snapshot::Small(Box::new(*s), Box::new(*d))
    }
}

impl Held for Large {
    fn hold(s: &State<Self>, d: &Decision<Self>) -> Snapshot {
        Snapshot::Large(Box::new(s.clone()), Box::new(d.clone()))
    }
}

/// A decision of a saved game with the state it was asked in, in the layout the game was
/// played in, kept after the walk has moved on.
#[derive(Clone)]
pub enum Snapshot {
    Small(Box<State<Small>>, Box<Decision<Small>>),
    Large(Box<State<Large>>, Box<Decision<Large>>),
}

impl Snapshot {
    pub fn kind(&self) -> DecisionKind {
        match self {
            Snapshot::Small(_, d) => d.kind,
            Snapshot::Large(_, d) => d.kind,
        }
    }

    /// How many candidates the decision has.
    pub fn len(&self) -> usize {
        match self {
            Snapshot::Small(_, d) => d.len(),
            Snapshot::Large(_, d) => d.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// [`duel`] at this decision.
    pub fn duel(
        &self,
        t: &GameTable,
        settings: Settings,
        seed: u64,
        a: Choice,
        b: Choice,
    ) -> vellum_search::AnchorCheck {
        match self {
            Snapshot::Small(s, d) => duel(t, settings, seed, s, d, a, b),
            Snapshot::Large(s, d) => duel(t, settings, seed, s, d, a, b),
        }
    }
}

/// The fields of a game log's line this reads.
#[derive(Deserialize)]
struct LogLine {
    seat: u8,
    choice: u16,
    search: Option<Searched>,
}

/// A logged search's root: each candidate's visits and summed rewards.
#[derive(Deserialize)]
pub struct Searched {
    pub visits: Vec<u32>,
    pub rewards: Vec<f64>,
    /// Each candidate's mean reward for the decider averaged over the trees, none if never
    /// visited; empty in a log written before it was kept (`match_log::game::Searched`).
    #[serde(default)]
    pub means: Vec<Option<f64>>,
    pub anchor: Option<AnchorRecord>,
}

/// One searched decision where greedy's answer differs from the search's choice.
struct Differs {
    game: String,
    /// The table of the game the decision was played in.
    table: Rc<GameTable>,
    board: Snapshot,
    search: Choice,
    greedy: Choice,
    /// The search's choice's mean less greedy's and the noise threshold for that difference.
    /// None if the search never measured one of the choices.
    lead: Option<(f64, f64)>,
    /// The decision as a transcript shows it, with both candidates' visits and means.
    line: String,
}

pub fn main(catalog: &'static Catalog, args: &[String]) -> Result<(), String> {
    let usage = || {
        "usage: vellum_cli anchor-replay <run-dir> <entrant> [--examples N] [--recheck N] \
         [--guarded]"
            .to_owned()
    };
    let [dir, entrant, flags @ ..] = args else {
        return Err(usage());
    };
    let (mut examples, mut recheck) = (12, 0);
    let only_guarded = flags.iter().any(|f| f == "--guarded");
    let flags: Vec<&String> = flags.iter().filter(|f| *f != "--guarded").collect();
    for pair in flags.chunks(2) {
        let n = pair.get(1).and_then(|n| n.parse().ok()).ok_or_else(usage)?;
        match pair[0].as_str() {
            "--examples" => examples = n,
            "--recheck" => recheck = n,
            _ => return Err(usage()),
        }
    }
    print!(
        "{}",
        replay(
            catalog,
            Path::new(dir),
            entrant,
            examples,
            recheck,
            only_guarded
        )?
    );
    Ok(())
}

fn replay(
    catalog: &'static Catalog,
    dir: &Path,
    entrant: &str,
    examples: usize,
    recheck: usize,
    only_guarded: bool,
) -> Result<String, String> {
    let bad = || format!("{entrant:?} is no long-think entrant (family@budget)");
    let (family, budget) = entrant.split_once('@').ok_or_else(bad)?;
    let family: Family = family.parse()?;
    let work = parse_work(budget).ok_or_else(bad)?;
    let mut found = Anchored {
        family,
        only_guarded,
        searched: 0,
        differs: Vec::new(),
        current: None,
    };
    let played = walk(catalog, dir, entrant, &mut found)?;
    let Anchored {
        searched, differs, ..
    } = found;
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX));
    let settings = Settings {
        family,
        work,
        threads,
        miniature: None,
    };
    let fresh = rechecked(settings, &differs, recheck);
    Ok(report(
        entrant, played, searched, &differs, &fresh, examples,
    ))
}

/// What [`replay`] collects as it walks: the searched decisions, and those where greedy's
/// answer differs from the search's.
struct Anchored {
    family: Family,
    only_guarded: bool,
    searched: u32,
    differs: Vec<Differs>,
    /// The rollout policy is built for each game's table, the first time the game is visited.
    current: Option<(String, Rc<GameTable>, RolloutPolicy)>,
}

impl Walker for Anchored {
    fn visit<L: Held>(
        &mut self,
        game: &str,
        table: &GameTable,
        s: &State<L>,
        d: &Decision<L>,
        choice: u16,
        search: &Searched,
        names: [&str; 2],
    ) {
        self.searched += 1;
        if self.current.as_ref().is_none_or(|(g, ..)| g != game) {
            let policy = self.family.rollout_policy(table);
            self.current = Some((game.to_owned(), Rc::new(table.clone()), policy));
        }
        let (_, shared, policy) = self.current.as_ref().expect("the game's table");
        let t = shared.as_ref();
        let mut x = Scratch::new();
        let obs = observe(s, t, &mut x, d.decider);
        let greedy = policy.choose(t, obs, d);
        let counted = !self.only_guarded
            || guarded(
                t,
                policy,
                obs,
                d,
                greedy,
                Choice(choice),
                self.family.options,
            );
        if greedy.index() == choice || !counted {
            return;
        }
        let mean = |c: u16| {
            let v = f64::from(search.visits[usize::from(c)]);
            (v > 0.0).then(|| (search.rewards[usize::from(c)] / v, v))
        };
        let pair = search.anchor.filter(|a| {
            a.pairs.is_some_and(|n| n >= 2) && a.search == choice && a.greedy == greedy.index()
        });
        let lead = if let Some(pair) = pair {
            Some((pair.lead, PAIRED_ERRORS * pair.error))
        } else {
            mean(choice)
                .zip(mean(greedy.index()))
                .map(|((mc, vc), (mg, vg))| {
                    let var = |m: f64, v: f64| m * (1.0 - m) / v;
                    (mc - mg, ANCHOR_ERRORS * (var(mc, vc) + var(mg, vg)).sqrt())
                })
        };
        let mut transcript = Transcript::new(names);
        transcript.decision(t, s, d, Choice(choice), &[]);
        let shown = transcript.text().lines().last().unwrap_or_default().trim();
        let label = |c: u16| mean(c).map_or("unvisited".to_owned(), |(m, v)| format!("{v} {m:.3}"));
        self.differs.push(Differs {
            game: game.to_owned(),
            table: Rc::clone(shared),
            board: L::hold(s, d),
            search: Choice(choice),
            greedy,
            lead,
            line: format!(
                "{:?}: {shown}  search [{choice}] {}  greedy [{}] {}",
                d.kind,
                label(choice),
                greedy.index(),
                label(greedy.index())
            ),
        });
    }
}

/// What [`walk`] calls at each of the entrant's searched decisions: the game, its table, the
/// state, the decision, the logged answer, the search's root visits and rewards, and the
/// seats' names for a transcript. The game may have been played in either layout, so the
/// method is generic over it.
pub trait Walker {
    #[allow(clippy::too_many_arguments)]
    fn visit<L: Held>(
        &mut self,
        game: &str,
        table: &GameTable,
        s: &State<L>,
        d: &Decision<L>,
        choice: u16,
        search: &Searched,
        names: [&str; 2],
    );
}

/// Replays each of the run's games `entrant` played from its seed through its log, calling
/// `visit` at each of the entrant's searched decisions ([`Walker`]). Returns the games
/// walked; crashed ones are skipped. In a game the entrant played against itself, only the
/// seat of the game's first side is visited.
pub fn walk(
    catalog: &'static Catalog,
    dir: &Path,
    entrant: &str,
    visit: &mut impl Walker,
) -> Result<u32, String> {
    struct OneSeat<'a, W>(&'a str, &'a mut W);
    impl<W: Walker> GameWalker for OneSeat<'_, W> {
        fn visit<L: Held>(
            &mut self,
            g: &GameLine,
            t: &GameTable,
            s: &State<L>,
            d: &Decision<L>,
            choice: u16,
            search: &Searched,
        ) {
            let entrant = self.0;
            let seat = g
                .seat_of(entrant)
                .expect("the entrant played the game it walks");
            if d.player.index() != usize::from(seat) {
                return;
            }
            let names = if seat == 0 {
                [entrant, "opponent"]
            } else {
                ["opponent", entrant]
            };
            self.1.visit(&g.game, t, s, d, choice, search, names);
        }
    }
    walk_games(catalog, dir, entrant, &mut OneSeat(entrant, visit))
}

/// What [`walk_games`] calls: [`Walker`], but given the game's whole line and called in every
/// seat the entrant played.
pub trait GameWalker {
    fn visit<L: Held>(
        &mut self,
        g: &GameLine,
        t: &GameTable,
        s: &State<L>,
        d: &Decision<L>,
        choice: u16,
        search: &Searched,
    );
}

/// Like [`walk`], but `visit` gets the game's whole line and is called in every seat the
/// entrant played: both seats of a game it played against itself. Each game replays on the
/// table of the decks its record names ([`crate::game::saved_table`]), in the layout it was
/// played in ([`Start`]).
pub fn walk_games(
    catalog: &'static Catalog,
    dir: &Path,
    entrant: &str,
    visit: &mut impl GameWalker,
) -> Result<u32, String> {
    let mut played = 0;
    let games_file = dir.join("games.jsonl");
    for g in games(dir)? {
        let t = crate::game::saved_table(catalog, &games_file, g.decks.as_ref())?;
        let seats = [
            (g.a == entrant).then_some(g.seat),
            (g.b == entrant).then_some(1 - g.seat),
        ];
        if seats == [None, None] {
            continue;
        }
        played += 1;
        let lines: Vec<LogLine> = log(dir, &g)?;
        match start(dir, &t, &g)? {
            Start::Small(s) => walk_in(&t, &g, *s, seats, lines, visit)?,
            Start::Large(s) => walk_in(&t, &g, *s, seats, lines, visit)?,
        }
    }
    Ok(played)
}

/// Walks game `g` from `s`, as [`walk_games`] does, in the layout of `s`.
#[allow(clippy::large_types_passed_by_value)] // The state the game is stepped on.
fn walk_in<L: Held>(
    t: &GameTable,
    g: &GameLine,
    mut s: State<L>,
    seats: [Option<u8>; 2],
    lines: Vec<LogLine>,
    visit: &mut impl GameWalker,
) -> Result<(), String> {
    let mut x = Scratch::new();
    for line in lines {
        let d = logged_decision(&mut s, t, &mut x, g, line.seat, line.choice)?;
        if let Some(search) = line
            .search
            .as_ref()
            .filter(|_| seats.contains(&Some(line.seat)))
        {
            visit.visit(g, t, &s, &d, line.choice, search);
        }
        apply(&mut s, t, &mut x, &mut Replay, Choice(line.choice));
    }
    Ok(())
}

/// Fresh leads, by index into `differs`, for `n` of the decisions the widest margin switches,
/// spread evenly over them: each the search's choice's lead over greedy's answer from a new
/// seed, the budget split between the two.
fn rechecked(settings: Settings, differs: &[Differs], n: usize) -> Vec<(usize, f64)> {
    let widest = MARGINS[MARGINS.len() - 1];
    let switched: Vec<usize> = (0..differs.len())
        .filter(|&i| switches(&differs[i], widest))
        .collect();
    if n == 0 || switched.is_empty() {
        return Vec::new();
    }
    let step = (switched.len() as f64 / n as f64).max(1.0);
    (0..n.min(switched.len()))
        .map(|k| switched[(k as f64 * step) as usize])
        .map(|i| {
            let d = &differs[i];
            let duel = d.board.duel(
                &d.table,
                settings,
                0x5EED_A11C ^ i as u64,
                d.search,
                d.greedy,
            );
            eprintln!(
                "rechecked {}: lead {:+.4} ± {:.4}",
                i, duel.lead, duel.error
            );
            (i, duel.lead)
        })
        .collect()
}

/// Whether the anchor would play greedy's answer over the search's choice at `margin`.
fn switches(d: &Differs, margin: f64) -> bool {
    d.lead.is_none_or(|(lead, noise)| lead <= margin.max(noise))
}

fn report(
    entrant: &str,
    played: u32,
    searched: u32,
    differs: &[Differs],
    fresh: &[(usize, f64)],
    examples: usize,
) -> String {
    let mut out = String::new();
    let games = f64::from(played.max(1));
    let share = |n: usize| 100.0 * n as f64 / f64::from(searched.max(1));
    let _ = writeln!(
        out,
        "{entrant}: {played} games, {searched} searched decisions; greedy's answer differs \
         at {} ({:.1}%), {} of them unvisited",
        differs.len(),
        share(differs.len()),
        differs.iter().filter(|d| d.lead.is_none()).count()
    );
    let _ = writeln!(
        out,
        "\nmargin  switched        a game  logged cost a game (net, gross)  fresh cost a game"
    );
    let mut recommended = None;
    for margin in MARGINS {
        let switched: Vec<&Differs> = differs.iter().filter(|d| switches(d, margin)).collect();
        let leads = switched.iter().filter_map(|d| d.lead.map(|(l, _)| l));
        let net: f64 = leads.clone().sum::<f64>() / games;
        let gross: f64 = leads.map(|l| l.max(0.0)).sum::<f64>() / games;
        let sample: Vec<f64> = fresh
            .iter()
            .filter(|&&(i, _)| switches(&differs[i], margin))
            .map(|&(_, lead)| lead)
            .collect();
        let per_game = switched.len() as f64 / games;
        let fresh_cost = if sample.is_empty() {
            "-".to_owned()
        } else {
            let (mean, error) = mean_and_error(&sample);
            format!(
                "{:+.4} ± {:.4} ({} rechecked)",
                per_game * mean,
                per_game * error,
                sample.len()
            )
        };
        let _ = writeln!(
            out,
            "{margin:<6}  {:>5} ({:>4.1}%)  {per_game:>6.1}  {net:+.4}, {gross:.4}  \
             {fresh_cost}",
            switched.len(),
            share(switched.len()),
        );
        if gross <= COST_MAX {
            recommended = Some(margin);
        }
    }
    let _ = writeln!(
        out,
        "\nrecommended margin by the logged cost (the largest costing at most {COST_MAX} a \
         game, gross): {}",
        recommended.map_or("none".to_owned(), |m| m.to_string())
    );
    let margin = 0.01;
    let _ = writeln!(out, "\nswitched at {margin}, by kind:");
    let mut kinds: Vec<(DecisionKind, usize, Vec<f64>)> = Vec::new();
    for (i, d) in differs.iter().enumerate() {
        if !switches(d, margin) {
            continue;
        }
        let k = d.board.kind();
        let at = kinds.iter().position(|e| e.0 == k).unwrap_or_else(|| {
            kinds.push((k, 0, Vec::new()));
            kinds.len() - 1
        });
        kinds[at].1 += 1;
        kinds[at]
            .2
            .extend(fresh.iter().filter(|e| e.0 == i).map(|e| e.1));
    }
    kinds.sort_by_key(|e| std::cmp::Reverse(e.1));
    for (kind, n, leads) in kinds {
        let fresh = if leads.is_empty() {
            String::new()
        } else {
            let (mean, error) = mean_and_error(&leads);
            format!("  fresh lead {mean:+.4} ± {error:.4} over {}", leads.len())
        };
        let _ = writeln!(
            out,
            "  {kind:?}: {n} ({:.1} a game){fresh}",
            n as f64 / games
        );
    }
    let _ = writeln!(out, "\nswitched at {margin}, the first {examples}:");
    for d in differs
        .iter()
        .filter(|d| switches(d, margin))
        .take(examples)
    {
        let _ = writeln!(out, "  {}  {}", d.game, d.line.trim());
    }
    out
}

/// The mean of `xs` and its standard error.
pub fn mean_and_error(xs: &[f64]) -> (f64, f64) {
    let n = xs.len() as f64;
    let mean = xs.iter().sum::<f64>() / n;
    if xs.len() < 2 {
        return (mean, 0.0);
    }
    let variance = xs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    (mean, (variance / n).sqrt())
}
