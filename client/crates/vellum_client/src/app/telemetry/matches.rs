//! Match and game telemetry events (`match_started` and `game_finished`).

use std::collections::BTreeMap;
use std::time::Instant;

use vellum_protocol::{DECKS, StartRequest};
use vellum_session::SessionId;
use vellum_session::protocol::{LossReason, OutcomeView, Side};
use vellum_telemetry::Event;

use super::{ErrorCounts, Kind};
use crate::field::GameMeasures;

/// The engine steps a decision the opponent searches for each level of the effort slider.
const WORK_PER_LEVEL: u64 = 400_000;

/// A `SessionCommand::Start` waiting for its session to start.
pub(super) struct PendingMatch {
    pub decks: Vec<String>,
    pub effort: String,
}

impl PendingMatch {
    pub(super) fn from_request(request: &StartRequest) -> Self {
        let deck = deck_key(&request.deck);
        let theirs = (request.opponent_deck.as_deref()).map_or_else(|| deck.clone(), deck_key);
        let opponent = match request.work {
            Some(work) if request.agent == vellum_search::CHAMPION => {
                vellum_search::champion_at(work)
            }
            _ => request.agent.clone(),
        };
        Self {
            decks: vec![deck, theirs],
            effort: effort_of(&opponent),
        }
    }
}

/// Metadata kept per started session so `game_finished` can join its `game` id and measure its
/// duration even if a previous game finishes after a new one starts.
pub(super) struct StartedGame {
    pub session: SessionId,
    pub game: Option<String>,
    pub started_at: Instant,
}

/// Builds the `game_finished` event from the game's outcome, measures, and error counts.
pub(super) fn game_finished_event(
    outcome: &OutcomeView,
    turns: u32,
    duration_s: f64,
    measures: Option<&GameMeasures>,
    game_errors: ErrorCounts,
    game: Option<String>,
) -> Event {
    let mut errors = BTreeMap::new();
    for kind in Kind::ALL {
        let count = game_errors.get(kind);
        if count > 0 {
            errors.insert(kind.name().to_owned(), count);
        }
    }
    Event::GameFinished {
        result: outcome_result(outcome).to_owned(),
        turns,
        duration_s,
        frame_ms: measures
            .and_then(|m| m.frame_ms)
            .map(|p| [p.p50, p.p95, p.p99]),
        late_frames: measures.map(|m| m.late_frames),
        decision_thinking_ms: measures
            .and_then(|m| m.ai_think_ms)
            .map(|p| [p.p50, p.p95, p.p99, p.max]),
        decision_wall_ms: measures
            .and_then(|m| m.ai_wall_ms)
            .map(|p| [p.p50, p.p95, p.p99, p.max]),
        peak_memory_mb: measures.and_then(|m| m.peak_memory_bytes).map(megabytes),
        errors,
        game,
    }
}

/// The built-in deck key for `deck`, or `"custom"` when `deck` is not in [`DECKS`].
fn deck_key(deck: &str) -> String {
    if deck == vellum_protocol::RANDOM_DECK || DECKS.iter().any(|choice| choice.key == deck) {
        deck.to_owned()
    } else {
        "custom".to_owned()
    }
}

/// The AI effort in levels parsed from the opponent agent name, or the agent name when it
/// carries no work.
fn effort_of(opponent: &str) -> String {
    let work = if opponent == vellum_search::CHAMPION {
        Some(vellum_search::DEEP_WORK)
    } else {
        opponent
            .rsplit_once('@')
            .and_then(|(_, work)| vellum_search::parse_work(work))
    };
    match work {
        Some(work) => (work / WORK_PER_LEVEL).to_string(),
        None => opponent.to_owned(),
    }
}

/// Bytes rounded to the nearest whole megabyte (2^20 bytes).
fn megabytes(bytes: u64) -> u64 {
    const MB: u64 = 1 << 20;
    bytes.saturating_add(MB / 2) / MB
}

/// The `result` string `game_finished` sends for `outcome`.
fn outcome_result(outcome: &OutcomeView) -> &'static str {
    match outcome {
        OutcomeView::Win {
            reason: LossReason::Concede,
            ..
        } => "concession",
        OutcomeView::Win {
            winner: Side::YOU, ..
        } => "win",
        OutcomeView::Win {
            winner: Side::OPPONENT,
            ..
        } => "loss",
        OutcomeView::Win { .. } => unreachable!("two seats"),
        OutcomeView::Draw => "draw",
        OutcomeView::Stalled { .. } => "stalled",
    }
}
