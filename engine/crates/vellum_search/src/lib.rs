//! The agents (architecture §19.1): everything that plays the game, behind one trait. The
//! seeded [`RandomAgent`] fuzzes; the [`GreedyAgent`] is the [`RolloutPolicy`] search plays
//! rollouts with; [`Mcts`] searches with it; the [`ExpertAgent`] plays by hand-written rules,
//! and the [`FrozenExpertAgent`] is a copy of it that never changes, the bar general agents
//! are measured against. [`AGENTS`] names every agent a game can be played against.

// A characteristic is read through a `State` query, not a printed face (engine/clippy.toml).
// Cargo requires the workspace lint settings to be inherited as a unit, so this one is here.
#![deny(clippy::disallowed_methods)]

pub mod calibrate;
mod combat;
pub mod decking;
mod estimate;
mod eval;
mod expert;
mod greedy;
mod long;
mod mcts;
mod opponents;
mod overlay;
pub mod pace;
mod rollout;
pub mod stop;
pub mod threat;
mod trees;
mod values;
mod wide;

use serde::{Deserialize, Serialize};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{Choice, Decision, GameTable, Observation};
use vellum_engine::{Large, Layout, Small};

pub use eval::{
    FEATURES, Features, NAMES, Values, WEIGHTS, evaluate, features, linear, logit, outcome_values,
    sigmoid, softmax,
};
pub use expert::ExpertAgent;
pub use greedy::GreedyAgent;
#[doc(hidden)]
pub use long::turn_replayed;
pub use long::{
    AdaptiveReport, DecisionClass, Ending, Escalation,
};
pub use long::{
    ANCHOR_ERRORS, ANCHOR_MARGIN, AnchorCheck, EVAL_STEPS, Family, Leaf, LongSearch, Method,
    Miniature, Options, PAIRED_ERRORS, PairedRollouts, PairedScores, Phases, ROLLOUT_TEMPERATURE,
    RolloutPair, Settings, TURN_DISCOUNT, TreeReport, TurnReport, Visits, WORLD_STEPS, guarded,
    value as outcome_value,
};
pub use mcts::{Budget, Mcts, Search, Sight, rollouts_run};
use opponents::adaptive_searcher;
pub use opponents::{adaptive, adaptive_at, adaptive_work};
pub use overlay::tuning_mismatches;
pub use rollout::{
    COUNTER_MIN, Inline, PolicyWeights, REMOVAL_MIN, RolloutPolicy, Rules, Softmax, rollout,
    rollout_to, soft_rollout, soft_rollout_after, soft_rollout_to,
};
pub use values::{CardInfo, CardValues, Knowledge};
#[doc(hidden)]
pub use wide::replayed;

/// The fixed reference opponent, retaining the live expert for games that widen.
pub struct FrozenExpertAgent {
    frozen: vellum_search_frozen::FrozenExpertAgent,
    table: GameTable,
    seed: u64,
}

impl FrozenExpertAgent {
    pub fn new(table: &GameTable, seed: u64) -> Self {
        Self {
            frozen: vellum_search_frozen::FrozenExpertAgent::new(table),
            table: table.clone(),
            seed,
        }
    }
}

impl Agent for FrozenExpertAgent {
    fn choose(&mut self, obs: Observation<'_>, d: &Decision, at: AgentDecision) -> Choice {
        self.frozen.choose(obs, d, at.rng(self.seed))
    }
}

impl Widen for FrozenExpertAgent {
    type Large = ExpertAgent<Large>;

    fn widen(&self) -> Self::Large {
        ExpertAgent::new(&self.table, self.seed)
    }
}

/// A decision's index among one agent's own, from 0, unsearched ones included: not its index
/// in the game, which counts both players' decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentDecision(pub u32);

impl AgentDecision {
    /// The decision after this one.
    #[must_use]
    pub fn next(self) -> Self {
        AgentDecision(self.0 + 1)
    }

    /// This decision, stepping `self` on to the next: how a caller that asks an agent every
    /// one of its decisions in order counts them.
    #[must_use]
    pub fn take(&mut self) -> Self {
        let at = *self;
        *self = at.next();
        at
    }

    /// The random stream an agent seeded with `seed` draws from for this decision alone: a
    /// pure function of the seed and the decision's index, so an agent asked its decision `n`
    /// draws the same whatever it was asked before, or whether it was asked at all.
    #[must_use]
    pub fn rng(self, seed: u64) -> SplitMix64 {
        // The stream's `n`th draw seeds the decision's own stream, rather than the stream
        // started `n` draws on, whose draws would repeat the next decision's one place later.
        let mut seeds = SplitMix64::new(seed);
        seeds.skip(u64::from(self.0));
        SplitMix64::new(seeds.next_u64())
    }
}

/// A player: answers decisions from what its seat can see.
///
/// Each call names the decision's index among the agent's own, `at`, counted by the caller,
/// and an agent's randomness for that decision comes from its seed and `at` alone
/// ([`AgentDecision::rng`]). An agent therefore has no stream to keep in step with the game:
/// a game resumed from its save, whose replay answers the agent's recorded decisions without
/// asking it, or taken back by an undo, asks it the next decision by its index and it answers
/// as the uninterrupted game's agent did. An agent that keeps something else from one decision
/// to the next ([`Mcts`] keeps its trees) must treat an `at` other than the one after its last
/// as a game that jumped there, and forget what it kept.
pub trait Agent<L: Layout = Small> {
    fn choose(&mut self, obs: Observation<'_, L>, d: &Decision<L>, at: AgentDecision) -> Choice;

    /// The search behind the last answer; none if it was answered without one, or by an
    /// agent that does not search.
    fn last_search(&self) -> Option<&Search> {
        None
    }

    /// For an agent a game resumed midway must rebuild ([`Mcts::resumed`]) because it keeps
    /// something besides its seed from one decision to the next, the decision the rebuilt
    /// agent must be asked first to play on as this one; none for an agent that answers each
    /// decision from the game, its seed and the decision's index alone.
    fn resume_point(&self) -> Option<AgentDecision> {
        None
    }
}

/// A boxed agent, as the registry builds them, plays like the agent inside.
impl<L: Layout, T: Agent<L> + ?Sized> Agent<L> for Box<T> {
    fn choose(&mut self, obs: Observation<'_, L>, d: &Decision<L>, at: AgentDecision) -> Choice {
        (**self).choose(obs, d, at)
    }

    fn last_search(&self) -> Option<&Search> {
        (**self).last_search()
    }

    fn resume_point(&self) -> Option<AgentDecision> {
        (**self).resume_point()
    }
}

/// An agent for a player game, which plays in [`Small`] and, should the game outgrow it, goes
/// on in [`Large`]: an agent of both layouts.
pub trait GameAgent: Agent<Small> + Agent<Large> {}

impl<T: Agent<Small> + Agent<Large> + ?Sized> GameAgent for T {}

/// A [`Small`] agent that can play on in [`Large`] as it would have in `Small`, with the same
/// seed and whatever else it keeps from one decision to the next.
pub trait Widen: Agent<Small> {
    type Large: Agent<Large>;

    fn widen(&self) -> Self::Large;
}

/// A [`GameAgent`] made of a [`Small`] agent: once its game is widened into [`Large`], it
/// plays there as that agent widened ([`Widen`]), made the first time it is asked.
pub struct Widening<A: Widen> {
    small: A,
    large: Option<A::Large>,
}

impl<A: Widen> Widening<A> {
    pub fn new(small: A) -> Self {
        Self { small, large: None }
    }
}

impl<A: Widen> Agent<Small> for Widening<A> {
    fn choose(&mut self, obs: Observation<'_, Small>, d: &Decision, at: AgentDecision) -> Choice {
        self.small.choose(obs, d, at)
    }

    fn last_search(&self) -> Option<&Search> {
        self.small.last_search()
    }

    fn resume_point(&self) -> Option<AgentDecision> {
        self.small.resume_point()
    }
}

impl<A: Widen> Agent<Large> for Widening<A> {
    fn choose(
        &mut self,
        obs: Observation<'_, Large>,
        d: &Decision<Large>,
        at: AgentDecision,
    ) -> Choice {
        let small = &self.small;
        self.large
            .get_or_insert_with(|| small.widen())
            .choose(obs, d, at)
    }

    fn last_search(&self) -> Option<&Search> {
        self.large.as_ref().and_then(Agent::last_search)
    }

    fn resume_point(&self) -> Option<AgentDecision> {
        match &self.large {
            Some(large) => large.resume_point(),
            None => self.small.resume_point(),
        }
    }
}

/// Picks uniformly among the candidates, drawing each decision from its seed and the
/// decision's index ([`AgentDecision::rng`]), so a seed reproduces its games.
#[derive(Clone, Debug)]
pub struct RandomAgent {
    seed: u64,
}

impl RandomAgent {
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }
}

impl<L: Layout> Agent<L> for RandomAgent {
    fn choose(&mut self, _obs: Observation<'_, L>, d: &Decision<L>, at: AgentDecision) -> Choice {
        Choice(at.rng(self.seed).below(d.len() as u64) as u16)
    }
}

/// An agent a game can be played against, by name: the registry the app and the CLI choose
/// opponents from.
#[derive(Clone, Copy, Debug)]
pub struct AgentInfo {
    pub name: &'static str,
    /// What a human calls it.
    pub title: &'static str,
    /// One line for a human choosing an opponent.
    pub description: &'static str,
    /// Builds the agent for a game from a seed, so a seed reproduces its games, and the
    /// budget a searching agent may spend on a decision; the others ignore it.
    pub new: fn(t: &GameTable, seed: u64, budget: Budget) -> Box<dyn GameAgent + Send>,
}

/// Every agent a human is offered, the default first: the adaptive opponent ([`ADAPTIVE`]),
/// then the original one ([`CHAMPION`]), kept so that the two can be compared. The desktop and
/// phone apps start every duel against the first, at the work the start screen's effort
/// slider sets ([`at_work`]).
pub static AGENTS: &[AgentInfo] = &[
    AgentInfo {
        name: ADAPTIVE,
        title: "Adaptive Searcher",
        description: "Plans its own turn deeply and answers routine moves quickly",
        new: adaptive_searcher,
    },
    AgentInfo {
        name: CHAMPION,
        title: "Deep Searcher",
        description: "Guesses at the cards it cannot see, thinking seconds a move",
        new: deep_searcher,
    },
];

/// The registry name of the adaptive opponent at [`DEEP_WORK`]: [`APP_OPPONENT`] dividing a
/// turn's work and time among its decisions ([`LongSearch::adaptive`]). At another work its
/// name is `adaptive-v1@20M` ([`adaptive_at`]).
pub const ADAPTIVE: &str = "adaptive-v1";

/// The name of the agent `name` at the effort slider's `work`: [`champion_at`] for
/// [`CHAMPION`], [`adaptive_at`] for [`ADAPTIVE`], and `name` itself for any other agent, whose
/// work the slider does not set.
#[must_use]
pub fn at_work(name: &str, work: u64) -> String {
    match name {
        CHAMPION => champion_at(work),
        ADAPTIVE => adaptive_at(work),
        _ => name.to_owned(),
    }
}

/// The registry name of the app's opponent at [`DEEP_WORK`], under which replays of games
/// against it at that work are recorded.
pub const CHAMPION: &str = "pimc72-hidden-30m-anchor";

/// The name of the app's opponent searching `work` engine steps a decision: [`CHAMPION`]
/// at [`DEEP_WORK`], and otherwise its family and work in the ladder's form
/// (`family@20M`), which [`agent_at_work`] builds and the CLI's tools read as an entrant.
#[must_use]
pub fn champion_at(work: u64) -> String {
    if work == DEEP_WORK {
        return CHAMPION.to_owned();
    }
    format!("{APP_OPPONENT}@{}", work_name(work))
}

/// `work` as a name spells it: `20M` for a whole number of millions, else the number.
pub(crate) fn work_name(work: u64) -> String {
    if work.is_multiple_of(1_000_000) {
        format!("{}M", work / 1_000_000)
    } else {
        work.to_string()
    }
}

/// The engine steps in `s`, a whole number with an optional scale: `k` for thousands, `M` for
/// millions, `G` for billions (`30M`).
#[must_use]
pub fn parse_work(s: &str) -> Option<u64> {
    let (digits, scale) = match s.as_bytes().last()? {
        b'k' => (&s[..s.len() - 1], 1_000),
        b'M' => (&s[..s.len() - 1], 1_000_000),
        b'G' => (&s[..s.len() - 1], 1_000_000_000),
        _ => (s, 1),
    };
    digits.parse::<u64>().ok()?.checked_mul(scale)
}

/// What ends a long-think agent's search of a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effort {
    /// A number of engine steps: the same move on any machine, as tournaments, `just play`,
    /// fixtures, tests and two-player games search.
    Steps(u64),
    /// A time limit counted from when the agent is asked, less the time the app's stage
    /// animated ([`stop::Wall`]): the AI seats of an interactive game with more than two
    /// players, which would otherwise make the human wait for each seat in turn.
    Deadline(std::time::Duration),
}

/// An [`Effort`] in `s`: engine steps as [`parse_work`] reads them, or a time limit in seconds
/// or milliseconds (`1.5s`, `250ms`).
#[must_use]
pub fn parse_effort(s: &str) -> Option<Effort> {
    use std::time::Duration;
    if let Some(ms) = s.strip_suffix("ms") {
        return ms
            .parse()
            .ok()
            .map(|ms| Effort::Deadline(Duration::from_millis(ms)));
    }
    if let Some(secs) = s.strip_suffix('s') {
        let secs: f64 = secs.parse().ok()?;
        return Duration::try_from_secs_f64(secs).ok().map(Effort::Deadline);
    }
    parse_work(s).map(Effort::Steps)
}

/// The time limit an interactive game with more than two players gives each AI seat's
/// decision at the default effort ([`DEEP_WORK`]).
pub const DEFAULT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(1);

/// The shortest and longest time limits the start screen's effort slider sets.
pub const DEADLINES: [std::time::Duration; 2] = [
    std::time::Duration::from_millis(250),
    std::time::Duration::from_secs(4),
];

/// The engine steps at the ends of the start screen's effort slider: 5 and 100 levels of
/// 400,000 steps.
pub const SLIDER_WORK: [u64; 2] = [2_000_000, 40_000_000];

/// The time limit for a decision at the effort the slider sets as `work` engine steps, from
/// [`DEADLINES`]' shortest at the slider's least work, through [`DEFAULT_DEADLINE`] at
/// [`DEEP_WORK`], to its longest at the slider's most, in a straight line between each pair.
#[must_use]
pub fn deadline_for(work: u64) -> std::time::Duration {
    let [least, most] = SLIDER_WORK;
    let [shortest, longest] = DEADLINES;
    let between = |from: (u64, std::time::Duration), to: (u64, std::time::Duration)| {
        let t = (work.clamp(from.0, to.0) - from.0) as f64 / (to.0 - from.0) as f64;
        from.1 + to.1.saturating_sub(from.1).mul_f64(t)
    };
    if work <= DEEP_WORK {
        between((least, shortest), (DEEP_WORK, DEFAULT_DEADLINE))
    } else {
        between((DEEP_WORK, DEFAULT_DEADLINE), (most, longest))
    }
}

/// The engine steps a long-think search under a deadline may spend at most: four times the
/// default, so that on any machine the deadline ends the search, not the steps, while the
/// steps still divide the time among the search's phases as they do the work.
pub const DEADLINE_WORK: u64 = 4 * DEEP_WORK;

/// The engine steps a decision the long-think agent `name` searches: [`DEEP_WORK`] for
/// [`CHAMPION`], the work of a `family@work` name, the slider's work of an adaptive opponent
/// ([`adaptive_work`]), and `None` for any other agent.
#[must_use]
pub fn named_work(name: &str) -> Option<u64> {
    if name == CHAMPION {
        return Some(DEEP_WORK);
    }
    if let Some(work) = adaptive_work(name) {
        return Some(work);
    }
    let (family, work) = name.rsplit_once('@')?;
    family.parse::<Family>().ok()?;
    parse_work(work).filter(|&work| work > 0)
}

/// The agent `name` names, as the registry or [`agent_at_work`] builds it, under `effort`.
/// [`Effort::Steps`] builds it as they do. Under [`Effort::Deadline`], a long-think agent
/// ([`CHAMPION`] or `family@work`) searches each decision until the deadline passes
/// ([`LongSearch::with_deadline`]) with up to [`DEADLINE_WORK`] steps; any other agent ignores
/// the deadline. `None` if `name` names no agent.
pub fn agent_with_effort(
    name: &str,
    t: &GameTable,
    seed: u64,
    budget: Budget,
    effort: Effort,
) -> Option<Box<dyn GameAgent + Send>> {
    // An adaptive opponent under a deadline (an AI seat of a game of more than two) searches
    // as the original one does there: the deadline already bounds each decision.
    let family = if name == CHAMPION || adaptive_work(name).is_some() {
        Some(APP_OPPONENT)
    } else {
        named_work(name).and_then(|_| name.rsplit_once('@')?.0.parse::<Family>().ok())
    };
    match (effort, family) {
        (Effort::Deadline(limit), Some(family)) => {
            Some(timed_family(t, seed, family, stop::Timing::wall(limit)))
        }
        _ => match agent(name) {
            Some(info) => Some((info.new)(t, seed, budget)),
            None => agent_at_work(name, t, seed),
        },
    }
}

/// A long-think search of `family` on every core under `timing`'s limit on each decision.
pub fn timed_family(
    t: &GameTable,
    seed: u64,
    family: Family,
    timing: stop::Timing,
) -> Box<dyn GameAgent + Send> {
    let settings = Settings {
        family,
        work: DEADLINE_WORK,
        threads: decision_threads(),
        miniature: None,
    };
    Box::new(Widening::new(
        LongSearch::<Small>::new(t, settings, seed).with_deadline(timing),
    ))
}

/// The long-think agent `name` names in the ladder's form, `family@work` (`family@20M`) or
/// `adaptive-v1@20M`, searching on every core, or `None` if `name` is not of that form.
pub fn agent_at_work(name: &str, t: &GameTable, seed: u64) -> Option<Box<dyn GameAgent + Send>> {
    if name != ADAPTIVE
        && let Some(work) = adaptive_work(name)
    {
        let clock: std::sync::Arc<dyn stop::Clock> = std::sync::Arc::new(stop::Elapsed);
        return Some(adaptive(t, seed, work, decision_threads(), Some(clock)));
    }
    let (family, work) = name.rsplit_once('@')?;
    let family: Family = family.parse().ok()?;
    let work = parse_work(work).filter(|&work| work > 0)?;
    Some(deep_family(t, seed, family, work))
}

/// Agents no longer offered, kept buildable by name so that games recorded against them can
/// still be reviewed, and so that tools and tests can still play them. A review re-searches
/// with today's search, so where the search has changed since (`TURN_DISCOUNT`, for one) it
/// may not choose as the game did.
pub static RETIRED: &[AgentInfo] = &[
    AgentInfo {
        name: "mcts-hidden-quick",
        title: "Quick Searcher",
        description: "Searches a few guesses at the cards it cannot see, answering in a moment",
        new: quick_searcher,
    },
    AgentInfo {
        name: "mcts-hidden",
        title: "Searcher",
        description: "Searches many guesses at the cards it cannot see, playing each out greedily",
        new: mcts_hidden,
    },
    AgentInfo {
        name: "random",
        title: "Random",
        description: "Chooses uniformly at random among its legal options",
        new: random,
    },
    AgentInfo {
        name: "greedy",
        title: "Greedy",
        description: "Plays its most valuable card, attacks when safe, never looks ahead",
        new: greedy,
    },
    AgentInfo {
        name: "expert",
        title: "Expert",
        description: "Plays by a strong player's rules for this deck, and works out combat",
        new: expert,
    },
    AgentInfo {
        name: "expert-frozen",
        title: "Frozen Expert",
        description: "The expert as it stood when retuned for this deck, kept as a fixed bar",
        new: expert_frozen,
    },
    AgentInfo {
        name: "mcts-omniscient",
        title: "Seer",
        description: "Cheats: searches the true game, your hand and its library order included",
        new: mcts_omniscient,
    },
    AgentInfo {
        name: "pimc18-omniscient-30m",
        title: "Deep Seer, unanchored",
        description: "Deep Seer before it held spells it was unsure of",
        new: deep_seer_unanchored,
    },
];

fn random(_t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(RandomAgent::new(seed))
}

fn greedy(t: &GameTable, _seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(GreedyAgent::new(t))
}

fn expert(t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(Widening::new(ExpertAgent::<Small>::new(t, seed)))
}

fn expert_frozen(t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(Widening::new(FrozenExpertAgent::new(t, seed)))
}

fn mcts_omniscient(t: &GameTable, seed: u64, budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(Widening::new(Mcts::<Small>::new(
        t,
        Sight::Omniscient,
        budget,
        seed,
    )))
}

fn mcts_hidden(t: &GameTable, seed: u64, budget: Budget) -> Box<dyn GameAgent + Send> {
    Box::new(Widening::new(Mcts::<Small>::new(
        t,
        Sight::Hidden,
        budget,
        seed,
    )))
}

/// The Searcher at [`Budget::QUICK`] whatever `budget` says: the budget phones used to give
/// it, which the phone's unattended game checks still play against.
fn quick_searcher(t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    mcts_hidden(t, seed, Budget::QUICK)
}

/// Deep Seer's family: the anchor alone. Deep Seer
/// (`pimc18/omniscient/rollout/tuned/anchor@30M`) was once offered as an opponent that cheats
/// by seeing the true game. Its family is kept as the base of the retired
/// `pimc18-omniscient-30m` and as a yardstick.
pub const DEEP_SEER: Family = Family {
    method: Method::Pimc { worlds: 18 },
    sight: Sight::Omniscient,
    leaf: Leaf::Rollout,
    knowledge: Knowledge::Tuned,
    options: Options {
        anchor: true,
        expert: false,
        guard: false,
        mid: false,
        means: false,
        hold: false,
        waste: false,
        combat: false,
        order: false,
        sure: false,
        paired: false,
        first: false,
        walker: false,
        prior: false,
        bonus: false,
        fitroll: false,
        fitroot: false,
        race: false,
        cede: false,
        scale_worlds: false,
    },
};

/// At its own priority in its own turn with an empty stack, it scores continuations of the
/// whole turn in as many worlds, dealt from what it can see, as the work budget allows. At
/// every other decision it deals 72 worlds as PIMC does. It spends up to 30M engine steps a
/// decision across all cores, regardless of the caller's `budget`.
///
/// It plays the ladder champion with the app's effort slider settings ([`APP_OPPONENT`]).
fn deep_searcher(t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    deep_family(t, seed, APP_OPPONENT, DEEP_WORK)
}

/// The desktop and phone opponent adds `scale-worlds` to [`DEEP_SEARCHER`] so the effort
/// slider also changes how many worlds turn search can score.
pub const APP_OPPONENT: Family = Family {
    options: Options {
        scale_worlds: true,
        ..DEEP_SEARCHER.options
    },
    ..DEEP_SEARCHER
};

/// The Deep Searcher's family, the ladder's champion, which `vellum_cli ladder` plays at the
/// proxy budget unless told otherwise.
/// The ladder added `guard` after a score of 52.4% over 574 games at 3M steps.
/// It added `sure`, `hold` and `combat` after a score of 53.3% over 430 games at 3M steps.
/// The ladder added `paired` after scoring 55.0% over 318 games at 3M steps.
/// It added `waste` after scoring 62.8% over 148 games at 1M steps.
/// It added `walker` after scoring 50.25% over 2,000 games at 3M steps, a match that ended
/// undecided at its cap while the blunder suite rose from 356 to 376 of 400.
/// It moved to the budgeted turn search (`turnbudget72`) after scoring 54.3% over 600 games
/// and 52.6% over 1,200 more at 3M steps, while the suite rose from 376 to 398 of 400.
/// It added `bonus` to limit the effect of speed on the score after a 48.9% match over
/// 746 games at 3M steps and 397 of 400 suite passes against the champion's 398.
/// It added `cede` after a pre-`bonus` comparison scored 49.5% over 2,000 games at 3M
/// steps, tied the blunder suite, and used 6.6% fewer engine steps per game.
pub const DEEP_SEARCHER: Family = Family {
    method: Method::TurnBudget,
    sight: Sight::Hidden,
    leaf: Leaf::Rollout,
    knowledge: Knowledge::Tuned,
    options: Options {
        anchor: true,
        expert: false,
        guard: true,
        mid: false,
        means: false,
        hold: true,
        waste: true,
        combat: true,
        order: false,
        sure: true,
        paired: true,
        first: false,
        walker: true,
        prior: false,
        bonus: true,
        fitroll: false,
        fitroot: false,
        race: false,
        cede: true,
        scale_worlds: false,
    },
};

/// `pimc18/omniscient/rollout/tuned@30M`, Deep Seer as docs/incidents/2026-11-06-deep-seer-misplays.md
/// found it.
fn deep_seer_unanchored(t: &GameTable, seed: u64, _budget: Budget) -> Box<dyn GameAgent + Send> {
    deep_family(t, seed, DEEP_SEER_UNANCHORED, DEEP_WORK)
}

/// Deep Seer's family before the anchor.
pub const DEEP_SEER_UNANCHORED: Family = Family {
    options: Options {
        anchor: false,
        ..DEEP_SEER.options
    },
    ..DEEP_SEER
};

/// The engine steps a long-think agent spends on each decision unless told otherwise: what the
/// start screen's effort slider sets by default.
pub const DEEP_WORK: u64 = 30_000_000;

/// A long-think search of `family` at `work` engine steps a decision, on every core.
pub fn deep_family(
    t: &GameTable,
    seed: u64,
    family: Family,
    work: u64,
) -> Box<dyn GameAgent + Send> {
    deep_family_on(t, seed, family, work, decision_threads(), None)
}

/// [`deep_family`] on `threads` threads, and for a benchmark, as a `miniature` search
/// ([`Settings::miniature`]). The moves do not depend on the thread count.
pub fn deep_family_on(
    t: &GameTable,
    seed: u64,
    family: Family,
    work: u64,
    threads: u32,
    miniature: Option<Miniature>,
) -> Box<dyn GameAgent + Send> {
    let settings = Settings {
        family,
        work,
        threads,
        miniature,
    };
    Box::new(Widening::new(LongSearch::<Small>::new(t, settings, seed)))
}

/// The threads a long-think search of a real decision runs on: one for each core.
pub(crate) fn decision_threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX))
}

/// The agent registered under `name`, including the greedy variants used by the CLI.
pub fn agent(name: &str) -> Option<&'static AgentInfo> {
    AGENTS
        .iter()
        .chain(RETIRED)
        .chain(greedy::VARIANTS)
        .find(|a| a.name == name)
}

/// Looks up an agent name and explains malformed greedy variant names.
pub fn find_agent(name: &str) -> Result<Option<&'static AgentInfo>, String> {
    let found = agent(name);
    if found.is_none() && name.starts_with("greedy+") {
        return Err(format!(
            "{name:?}: greedy rules are hold, waste, combat, walker, each at most once and in that order (walker requires combat). Fitted variants: greedy+fitted and greedy+hold+waste+combat+fitted"
        ));
    }
    Ok(found)
}
