//! The agent's decisions as a game plays, for an AI-play bug report ([`crate::bugs`]) and the
//! journal: each one's candidates as the UI names them, what it chose, how long it thought,
//! and the search behind it (each candidate's root visits summed over its trees, and its mean
//! reward averaged over them), as the agent itself ran it. `just review --agent recorded` searches a replay's
//! decisions again, but its searches are a fresh sample; these are the game's own.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use vellum_engine::GameTable;
use vellum_search::{Budget, Effort, GameAgent, Search};

use crate::SessionError;
use crate::protocol::{Kind, Step};

/// How many of the agent's latest decisions a game keeps.
pub const KEPT: usize = 200;

/// The agent's latest decisions, shared between a game and its session.
pub type AgentMoves = Arc<Mutex<Moves>>;

/// What a game's session calls with each of the agent's decisions as it is kept
/// ([`crate::Sessions::with_moves`]).
pub(crate) type OnMove = dyn Fn(&AgentMove) + Send + Sync;

/// The agent's latest [`KEPT`] decisions, oldest first, and what is told of each new one.
#[derive(Default)]
pub struct Moves {
    kept: VecDeque<AgentMove>,
    on_move: Option<Box<OnMove>>,
}

impl Moves {
    /// Calls `on_move` with each decision kept from now on.
    pub(crate) fn tell(&mut self, on_move: Box<OnMove>) {
        self.on_move = Some(on_move);
    }
}

/// One of the agent's decisions.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMove {
    /// Where its answer stands in the replay's choice log.
    pub log: usize,
    pub turn: u16,
    pub step: Step,
    pub kind: Kind,
    /// Each candidate, as the UI would name it to the agent's seat.
    pub candidates: Vec<String>,
    pub chosen: u16,
    /// How long it thought, in milliseconds: the wall time with the time the animation
    /// throttle was on taken out ([`vellum_search::pace`]). While the table animates the search
    /// keeps running on a third of the cores, so this leaves out some time in which searching
    /// went on; it is what the decision would take on a still table, not an exact count.
    pub ms: u64,
    /// Milliseconds from the start of the decision to its answer, including the throttle's
    /// pauses.
    pub wall_ms: u64,
    /// None for an answer made without a search: the agent does not search, or the decision
    /// had one sensible answer.
    pub search: Option<SearchView>,
}

/// A search, as [`Search`] records it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchView {
    /// The decision's index among the agent's own, and the one whose fresh search planted the
    /// trees it grew (itself, unless it reused them).
    pub decision: u32,
    pub chain: u32,
    pub rollouts: u32,
    /// Root visits brought from the decision before.
    pub inherited: u32,
    /// Engine steps spent.
    pub work: u64,
    /// Root visits per candidate, summed across the trees.
    pub visits: Vec<u32>,
    /// Mean reward per candidate for the agent, averaged over the trees ([`Search::means`]):
    /// none for one never visited.
    pub means: Vec<Option<f64>>,
    /// An anchored search's check of its choice against greedy's answer.
    pub anchor: Option<String>,
    /// For the adaptive opponent, the decision's class, why it escalated, its allowance of
    /// steps and time, the turn's credit left and what ended it
    /// ([`vellum_search::AdaptiveReport`]); left out for every other agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adaptive: Option<vellum_search::AdaptiveReport>,
}

impl SearchView {
    pub(crate) fn of(s: &Search) -> SearchView {
        SearchView {
            decision: s.decision.0,
            chain: s.chain.0,
            rollouts: s.rollouts,
            inherited: s.inherited,
            work: s.work,
            visits: s.visits.clone(),
            means: s.means.clone(),
            anchor: s.anchor.as_ref().map(|a| format!("{a:?}")),
            adaptive: s.adaptive,
        }
    }
}

/// A decision's thinking and wall times in milliseconds ([`AgentMove::ms`] and
/// [`AgentMove::wall_ms`]), for one that started at `started` and answered just now.
pub(crate) fn times(started: Instant) -> (u64, u64) {
    let now = Instant::now();
    times_at(started, now, vellum_search::pace::animating_for(started))
}

/// A decision's thinking and wall times in milliseconds, for one that ran from `started` to
/// `now` while the animation throttle was on for `animating` of it.
fn times_at(started: Instant, now: Instant, animating: Duration) -> (u64, u64) {
    let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
    let wall = now.saturating_duration_since(started);
    (ms(wall.saturating_sub(animating)), ms(wall))
}

/// Adds `m` to `moves`, forgetting the oldest past [`KEPT`], after telling the session's
/// callback of it, if it has one.
pub(crate) fn keep(moves: &AgentMoves, m: AgentMove) {
    let mut moves = moves.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(on_move) = &moves.on_move {
        on_move(&m);
    }
    if moves.kept.len() == KEPT {
        moves.kept.pop_front();
    }
    moves.kept.push_back(m);
}

/// The latest of `moves`, oldest first.
pub fn latest(moves: &AgentMoves) -> Vec<AgentMove> {
    moves
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .kept
        .iter()
        .cloned()
        .collect()
}

/// The English words the agent's reports name its candidates in: the reports are the AI's own
/// view, which no player reads in another language.
pub(crate) fn english() -> &'static vellum_words::Words {
    static ENGLISH: std::sync::LazyLock<vellum_words::Words> =
        std::sync::LazyLock::new(vellum_words::Words::english);
    &ENGLISH
}

impl AgentMove {
    /// The decision in a few lines, as `just review` prints one: the candidates, the choice,
    /// and each candidate's root visits and mean, the chosen one marked.
    pub fn describe(&self) -> String {
        let step = serde_json::to_value(self.step)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let kind = serde_json::to_value(self.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let chosen = self
            .candidates
            .get(usize::from(self.chosen))
            .map_or("?", String::as_str);
        let mut out = format!(
            "Turn {} {step}, {kind} (log {}): {chosen}, in {} ms ({} ms wall)",
            self.turn, self.log, self.ms, self.wall_ms
        );
        let Some(s) = &self.search else {
            out.push_str(", no search\n");
            return out;
        };
        writeln!(
            out,
            ", {} rollouts{}",
            s.rollouts,
            if s.chain == s.decision {
                String::new()
            } else {
                format!(", trees from its decision {}", s.chain)
            }
        )
        .expect("a String takes writes");
        for (i, name) in self.candidates.iter().enumerate() {
            let visits = s.visits.get(i).copied().unwrap_or(0);
            let mean = s
                .means
                .get(i)
                .copied()
                .flatten()
                .map_or("-".to_owned(), |m| format!("{m:.3}"));
            let mark = if i == usize::from(self.chosen) {
                "*"
            } else {
                " "
            };
            writeln!(out, "  {mark}[{i}] {visits:>7} {mean:>6}  {name}")
                .expect("a String takes writes");
        }
        if let Some(anchor) = &s.anchor {
            writeln!(out, "  anchor: {anchor}").expect("a String takes writes");
        }
        if let Some(adaptive) = &s.adaptive {
            writeln!(out, "  adaptive: {adaptive:?}").expect("a String takes writes");
        }
        out
    }
}

/// The name of the opponent `request` asks for, as the game records it: the agent it names at
/// the effort slider's work ([`vellum_search::at_work`]), for the session and the app's
/// telemetry alike.
///
/// The adaptive opponent ([`vellum_search::ADAPTIVE`]), the start screen's default, divides a
/// duel's turn among its decisions. A game of more than two players already gives each AI seat
/// a time limit ([`effort`]), so a request for the default there plays the opponent it played
/// before, [`vellum_search::CHAMPION`] at the same work. A request naming any other agent, the
/// original opponent included, gets that agent.
pub fn opponent(request: &crate::StartRequest) -> String {
    let seats = usize::from(request.opponents.unwrap_or(1)) + 1;
    let agent = if seats > 2 && request.agent == vellum_search::ADAPTIVE {
        vellum_search::CHAMPION
    } else {
        request.agent.as_str()
    };
    match request.work {
        Some(work) => vellum_search::at_work(agent, work),
        None => agent.to_owned(),
    }
}

/// A new agent of the kind named `name`, deciding from `seed`: a registered agent, or a
/// long-think agent named with its work (`family@20M`), as a game the start screen started at
/// another effort records its opponent.
pub(crate) fn new_agent(
    name: &str,
    t: &GameTable,
    seed: u64,
    budget: Budget,
) -> Result<Box<dyn GameAgent + Send>, SessionError> {
    if let Some(agent) = vellum_search::agent(name) {
        return Ok((agent.new)(t, seed, budget));
    }
    vellum_search::agent_at_work(name, t, seed).ok_or_else(|| SessionError::UnknownAgent {
        name: name.to_owned(),
    })
}

/// What ends a search by the agent named `name` in an AI seat of a game of `seats` players.
///
/// A game of more than two gives each AI seat a time limit ([`Effort::Deadline`]): with three
/// AI seats searching one after another at a step budget, the human would wait for each in
/// turn. The limit is [`vellum_search::DEFAULT_DEADLINE`] at the default effort and follows
/// the start screen's effort slider, which the agent's name records as its work
/// ([`vellum_search::champion_at`]), from 0.25 s to 4 s ([`vellum_search::deadline_for`]).
/// A game of two keeps its agent's step budget, so its moves depend on the seed alone.
pub fn effort(name: &str, seats: usize) -> Effort {
    let work = vellum_search::named_work(name).unwrap_or(vellum_search::DEEP_WORK);
    if seats > 2 {
        Effort::Deadline(vellum_search::deadline_for(work))
    } else {
        Effort::Steps(work)
    }
}

/// [`new_agent`] for an AI seat of a game of `seats` players, under that seat's [`effort`].
pub(crate) fn seat_agent(
    name: &str,
    t: &GameTable,
    seed: u64,
    budget: Budget,
    seats: usize,
) -> Result<Box<dyn GameAgent + Send>, SessionError> {
    vellum_search::agent_with_effort(name, t, seed, budget, effort(name, seats)).ok_or_else(|| {
        SessionError::UnknownAgent {
            name: name.to_owned(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_view_has_each_candidates_mean() {
        let search = Search {
            decision: vellum_search::AgentDecision(4),
            chain: vellum_search::AgentDecision(2),
            rollouts: 90,
            inherited: 10,
            work: 1000,
            visits: vec![60, 40, 0],
            rewards: vec![30.0, 30.0, 0.0],
            means: vec![Some(0.4), Some(0.75), None],
            anchor: None,
            turn: None,
            phases: None,
            adaptive: None,
        };
        let view = SearchView::of(&search);
        assert_eq!(view.means, vec![Some(0.4), Some(0.75), None]);
        assert_eq!((view.decision, view.chain), (4, 2));
    }

    #[test]
    fn describes_a_search_with_the_choice_marked() {
        let m = AgentMove {
            log: 12,
            turn: 7,
            step: Step::PrecombatMain,
            kind: Kind::Priority,
            candidates: vec!["Pass".to_owned(), "Cast Reprieve".to_owned()],
            chosen: 1,
            ms: 3000,
            wall_ms: 3400,
            search: Some(SearchView {
                decision: 5,
                chain: 5,
                rollouts: 100,
                inherited: 0,
                work: 1,
                visits: vec![40, 60],
                means: vec![Some(0.5), Some(0.61)],
                anchor: None,
                adaptive: None,
            }),
        };
        let text = m.describe();
        assert!(text.starts_with("Turn 7 precombatMain, priority (log 12): Cast Reprieve"));
        assert!(text.contains(" *[1]      60  0.610  Cast Reprieve"));
    }

    /// A decision made while the stage animated: its thinking time is the wall time less the
    /// throttle's time on, and the record that becomes `searches.json` carries both.
    #[test]
    fn thinking_time_leaves_out_the_throttle() {
        let started = Instant::now();
        let at = |ms| started + Duration::from_millis(ms);
        let changes = [(at(100), true), (at(400), false)];
        let now = at(1000);
        let animating = vellum_search::pace::animating_for_at(&changes, started, now);
        let (ms, wall_ms) = times_at(started, now, animating);
        assert_eq!((ms, wall_ms), (700, 1000));
        let m = AgentMove {
            log: 0,
            turn: 1,
            step: Step::PrecombatMain,
            kind: Kind::Priority,
            candidates: vec!["Pass".to_owned()],
            chosen: 0,
            ms,
            wall_ms,
            search: None,
        };
        let json = serde_json::to_value([&m]).expect("a move serializes");
        assert_eq!(json[0]["ms"], 700);
        assert_eq!(json[0]["wallMs"], 1000);
    }
}
