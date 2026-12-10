//! A game between a human seat and an agent, played synchronously: the core a session runs on
//! its thread, and that tests drive directly. It plays on view by view ([`Game::next_view`]):
//! as each step of the turn begins, before each of the agent's decisions, at each of the
//! human's, and at the end, so the human sees the agent's turn as it is played. Under the
//! smart stops the session also halts the human where the engine would pass them by, and
//! answers some of their decisions for them: passing to their own spell or trigger and in
//! combat after their own attack or no blocks, and ordering their triggers.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde_json::json;
use vellum_engine::card::Purpose;
use vellum_engine::chance::Chance;
use vellum_engine::event::{Event, LossCause, Tagged};
use vellum_engine::rng::SplitMix64;
use vellum_engine::state::{ObjectRef, Pending, StackEntry, StackItem};
use vellum_engine::{
    CardTable, Choice, Decision, DecisionKind, GameTable, Large, Outcome, PlayerSet, Profile,
    Relayout, Seat, Small, State, observe, two_player::TwoPlayerSeat as _,
};
use vellum_search::{Agent, AgentDecision, Budget, GameAgent};

use crate::ai::{self, AgentMove, AgentMoves, SearchView};
use crate::journal;
use crate::printings::Printings;
use crate::protocol::{CandidateIndex, DecisionId, PlayerView, SessionId, StopsSetting};
use crate::replay::{Entry, FORMAT_VERSION, ReplayFile};
use crate::{HandOver, Prepared, SessionError, StartGame};

mod boards;
mod passing;
mod playing;
mod prompts;
mod replaying;
mod stalls;
mod undo;
mod views;

use boards::{Boards, Snapshot, on_board};
use passing::PassingOn;
pub use passing::with_stops;
use playing::without_floating;
pub use undo::UNDO_POINTS;
use undo::{BeforeCast, UndoPoint};

/// The human's open decision, as a session records it: the one place an answer is checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenDecision {
    id: DecisionId,
    candidates: usize,
    /// The human may take back the cast it is part of ([`Game::cancel`]).
    cancellable: bool,
    /// The human may take back their latest answer ([`Game::undo`]).
    undoable: bool,
    /// The human may pass on to their next stop ([`Game::pass_on`]).
    passes_on: bool,
}

impl OpenDecision {
    fn new(id: DecisionId, open: &Open, cancellable: bool, undoable: bool) -> OpenDecision {
        OpenDecision {
            passes_on: false,
            id,
            candidates: match open {
                Open::Decision(d) => d.len(),
                Open::Halt => 1,
            },
            cancellable,
            undoable,
        }
    }

    pub fn id(self) -> DecisionId {
        self.id
    }

    /// Checks that the cast this decision, named `id`, is part of can be taken back.
    pub fn cancel(self, id: DecisionId) -> Result<(), SessionError> {
        if id != self.id {
            return Err(SessionError::StaleDecision {
                decision: id,
                open: self.id,
            });
        }
        if self.cancellable {
            Ok(())
        } else {
            Err(SessionError::NotCancellable)
        }
    }

    /// Checks that the human may take back their latest answer from this decision, named `id`.
    pub fn undo(self, id: DecisionId) -> Result<(), SessionError> {
        if id != self.id {
            return Err(SessionError::StaleDecision {
                decision: id,
                open: self.id,
            });
        }
        if self.undoable {
            Ok(())
        } else {
            Err(SessionError::NothingToUndo)
        }
    }

    /// Checks that the human may pass on to their next stop from this decision, named `id`,
    /// and returns the pass that begins it: a priority's first candidate.
    pub fn pass_on(self, id: DecisionId) -> Result<Answer, SessionError> {
        if id != self.id {
            return Err(SessionError::StaleDecision {
                decision: id,
                open: self.id,
            });
        }
        if self.passes_on {
            Ok(Answer {
                id,
                choice: Choice(0),
                continuation: false,
            })
        } else {
            Err(SessionError::NoPassOn)
        }
    }

    /// Checks that `index` answers this decision, named `id`.
    pub fn answer(self, id: DecisionId, index: CandidateIndex) -> Result<Answer, SessionError> {
        if id != self.id {
            return Err(SessionError::StaleDecision {
                decision: id,
                open: self.id,
            });
        }
        if usize::from(index.0) >= self.candidates {
            return Err(SessionError::NoSuchCandidate {
                index,
                candidates: self.candidates,
            });
        }
        Ok(Answer {
            id,
            choice: Choice(index.0),
            continuation: false,
        })
    }
}

/// A checked answer to an open decision, which only [`OpenDecision::answer`] makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    id: DecisionId,
    choice: Choice,
    continuation: bool,
}

impl Answer {
    /// Joins a follow-up the client answers for the player to the preceding choice for Undo.
    #[must_use]
    pub fn as_continuation(mut self) -> Self {
        self.continuation = true;
        self
    }
}

#[derive(Clone, Copy)]
enum ChoiceOrigin {
    Explicit,
    Continuation,
    Auto,
}

/// What the human must answer.
// One lives in a game at a time; it is cloned once per decision, never in a hot loop.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
enum Open {
    /// The engine's decision, in [`Large`] whatever the game's layout: the session keeps the
    /// game's decisions, stacks and events so, and the slots keep their numbers in either.
    Decision(Decision<Large>),
    /// A halt ([`Game::halts`]): the session stops the human where the engine passes their
    /// priority for them, and they go on with its one candidate.
    Halt,
}

/// Where a game stands between views.
#[derive(Clone, Debug)]
enum At {
    /// The game plays on from here without the human: before the first view, after an
    /// answer, or as a step begins.
    Playing,
    /// The agent makes this decision next.
    Agent(Decision<Large>),
    /// The human's open decision.
    Human(DecisionId, Open),
    /// The game is over; `cause`, why the loser lost, once a view has seen its
    /// [`Event::Lose`] (or the human conceded, [`Game::concede`]), and `hurt_by`, what dealt
    /// them the damage that last lowered their life ([`Game::hurt_by`]).
    Over {
        outcome: Outcome,
        cause: Option<LossCause<Large>>,
        hurt_by: Option<ObjectRef<Large>>,
    },
    /// Stopped by the stop flag before the agent's decision.
    Stopped,
}

/// A game in progress.
pub struct Game {
    table: GameTable,
    board: Boards,
    human: Seat,
    session: SessionId,
    agent: Box<dyn GameAgent + Send>,
    /// The index among the agent's own of its next decision: how many of its decisions the
    /// game has applied, whether the agent made them or a replay answered them from the record,
    /// so a game resumed from its save asks the agent the decision it would have been asked
    /// had it never stopped.
    agent_next: AgentDecision,
    /// The agent's latest decisions and their searches ([`crate::ai`]).
    moves: AgentMoves,
    /// An agent answering the human's decisions in their place, if any.
    stand_in: Option<Box<dyn GameAgent + Send>>,
    /// The index among the stand-in's own of the next decision it answers.
    stand_in_next: AgentDecision,
    /// When the stand-in hands the human's decisions back to them, if ever.
    hand_over: Option<HandOver>,
    review: Option<crate::ReviewViews>,
    /// Where the other seat's view of each update goes, if anywhere ([`Game::watch_across`]).
    across: Option<crate::AcrossViews>,
    at: At,
    /// The turn and step the latest view began, or the game's first.
    seen: vellum_engine::StepPosition,
    /// The stack as it was once the human's latest answer was applied, if they answered in
    /// this step: what they know of it ([`Game::own_top`]). With no answer yet in this step,
    /// they knew it empty, as every step begins
    /// ([CR 500.2](https://yawgatog.com/resources/magic-rules/#R5002): "A phase or step in
    /// which players receive priority ends when the stack is empty and all players pass in
    /// succession").
    answered: Option<Vec<StackEntry<Large>>>,
    /// Optional triggered ability "you may" answers already decided at target time: each
    /// entry's stack index, item, and whether the player accepted (`true`) or declined (`false`).
    may_answers: Vec<(usize, StackItem<Large>, bool)>,
    seq: u32,
    stops: StopsSetting,
    replay: ReplayFile,
    /// Set from another thread to stop the agent at its next decision.
    stop: Arc<AtomicBool>,
    /// What each seat's screen last showed, which its next script starts from.
    screens: [crate::script::Screen; 2],
    /// The engine's stack as its events have told it, each entry by the name both seats'
    /// scripts call it.
    names: crate::script::Names,
    /// The engine's events the latest view reported, each with its tag.
    events: Vec<Tagged<Large>>,
    /// What each of `events` came from, in step with them.
    said: Vec<crate::script::Said>,
    /// Faces of cards revealed for a free mulligan since the last view, captured before the
    /// shuffle rebinds library slots.
    pending_revealed: Vec<(crate::protocol::ObjectId, String, Option<String>)>,
    /// The revealed faces belonging to `events`, kept so both seats' views read the same faces.
    revealed: Vec<(crate::protocol::ObjectId, String, Option<String>)>,
    /// The events of the paused resolution the latest view was in, which it reported: the
    /// body executes them again as it goes on (architecture §7.3).
    paused: Vec<Tagged<Large>>,
    /// For each player, the source of the damage that last lowered their life, if damage
    /// rather than a loss of life did, among the events the views reported: what the end
    /// names when a player's life reaches 0.
    hurt_by: [Option<ObjectRef<Large>>; 2],
    /// The turn number and slots of cards that entered exile during that turn, for the
    /// inspector's "Entered Exile this turn." line.
    exiled_this_turn: (u16, Vec<crate::protocol::ObjectId>),
    /// Where the human's cast in progress began, while it can be taken back.
    before_cast: Option<BeforeCast>,
    /// The positions the human may go back to, one per answer, the latest last
    /// ([`Game::undo`]), at most [`UNDO_POINTS`].
    undo: VecDeque<UndoPoint>,
    /// How many undo points were dropped, the oldest first, to keep within [`UNDO_POINTS`].
    undo_dropped: usize,
    /// The human's pass on to their next stop, while it lasts.
    passing: Option<PassingOn>,
    /// Where the human's open decision passes on to, if it can ([`Game::pass_on`]).
    passes_on: Option<vellum_engine::StepTarget>,
    /// The coin flip's winner, who chooses who takes the first turn
    /// ([CR 103.1](https://yawgatog.com/resources/magic-rules/#R1031)), in a game begun by one.
    flip_winner: Option<Seat>,
    /// What the game's random events produced since it was last logged, and while a replay
    /// plays, what its record says they produced ([`vellum_engine::chance`]).
    chance: Chance,
    /// The state of the human's open prompt, where the session holds its shape's, with the
    /// decision it is for: made as that decision's view is drawn and changed by clicks.
    prompt: Option<(DecisionId, crate::prompt::Held)>,
    /// The picks still to make of the prompt the human's latest click answered.
    run: Option<crate::prompt::Run>,
    /// Which printing each visible card shows, in a game whose deck has several
    /// ([`crate::printings`]).
    printings: Printings,
}

impl Game {
    /// Sets up game `session`; [`Game::next_view`] plays it.
    pub fn new(
        cards: &'static CardTable,
        start: &StartGame,
        session: SessionId,
    ) -> Result<Game, SessionError> {
        Self::with_budget(cards, start, session, Budget::DEFAULT)
    }

    /// Sets up a game with the search budget chosen by its caller.
    pub fn with_budget(
        cards: &'static CardTable,
        start: &StartGame,
        session: SessionId,
        budget: Budget,
    ) -> Result<Game, SessionError> {
        let replay = ReplayFile::dealt(start);
        let (table, state) = replay.setup(cards)?;
        // The agent draws from its own stream, apart from the game's.
        let agent = ai::new_agent(
            &start.opponent,
            &table,
            SplitMix64::new(start.seed).next_u64(),
            budget,
        )?;
        let mut game = Game::assemble(table, &state, replay, start.human, session, agent);
        game.replay.chooser = game.flip_winner.map(Seat::get);
        game.printings = Printings::dealt(start.seed, &start.decks);
        Ok(game)
    }

    /// Sets up game `session` from a prepared position. Its replay file holds no decks or
    /// agent, so nothing can replay it.
    pub fn prepared(prepared: Prepared, session: SessionId) -> Game {
        let Prepared {
            table,
            mut state,
            human,
            stops,
            opponent,
            stand_in,
            hand_over,
            scripted,
        } = prepared;
        let base = if scripted {
            Profile {
                hides_pointless: PlayerSet::NOBODY,
                group_picks: PlayerSet::NOBODY,
                passes_identical_triggers: PlayerSet::NOBODY,
                ..Profile::SMART
            }
        } else {
            Profile::SMART
        };
        state.set_profile(with_stops(base, stops, human));
        let replay = ReplayFile {
            format_version: FORMAT_VERSION,
            legacy_waterbend: false,
            legacy_waterbend_mana: false,
            seed: 0,
            shared_deck: false,
            decks: [Vec::new(), Vec::new()],
            sideboards: [Vec::new(), Vec::new()],
            human: human.get(),
            opponent: String::new(),
            stops,
            chooser: None,
            from: None,
            log: Vec::new(),
            commit: None,
            stalls: Vec::new(),
        };
        let mut game = Game::assemble(table, &state, replay, human, session, opponent);
        game.stand_in = Some(stand_in);
        game.hand_over = hand_over;
        if state.shares_zones() {
            game.printings = Printings::shared_deck();
        }
        game
    }

    /// Hands the human's decisions back to them from the stand-in once `hand_over` says so
    /// ([`Prepared::hand_over`](crate::Prepared::hand_over)).
    pub(crate) fn hand_over_when(&mut self, hand_over: HandOver) {
        self.hand_over = Some(hand_over);
    }

    /// After setup, let either seat answer its own decisions and publish both views.
    pub(crate) fn review(&mut self, emit: crate::ReviewViews) {
        self.review = Some(emit);
    }

    fn reviewing(&self) -> bool {
        self.review.is_some() && self.hand_over.as_ref().is_none_or(|ready| ready())
    }

    pub(crate) fn publish_review(&mut self, first: &PlayerView) {
        if self.review.is_none() {
            return;
        }
        let second = self.opponent_view();
        if let Some(emit) = &self.review {
            emit(self.session, [first.clone(), second]);
        }
    }

    /// Draws the other seat's view of every update the human is sent, with its script, and
    /// sends it to `emit` just before the human's: what a recording of the game as the seat
    /// across the table sees it reads. The game plays as it would without it.
    pub(crate) fn watch_across(&mut self, emit: crate::AcrossViews) {
        self.across = Some(emit);
    }

    pub(crate) fn publish_across(&mut self) {
        if self.across.is_some() {
            let view = self.opponent_view();
            if let Some(emit) = &self.across {
                emit(view);
            }
        }
    }

    /// The other seat's view of the latest update, with its script: what a review game
    /// publishes beside the human's, and what the fuzz test checks.
    pub fn opponent_view(&mut self) -> PlayerView {
        self.draw_for(self.human.opponent())
    }

    fn assemble(
        table: GameTable,
        state: &State,
        replay: ReplayFile,
        human: Seat,
        session: SessionId,
        agent: Box<dyn GameAgent + Send>,
    ) -> Game {
        let flip_winner = match state.pending() {
            Pending::PlayOrDraw { chooser } => Some(*chooser),
            _ => None,
        };
        Game {
            seen: state.step_position(),
            answered: None,
            may_answers: Vec::new(),
            stops: replay.stops,
            table,
            board: Boards::new(state),
            human,
            session,
            agent,
            agent_next: AgentDecision(0),
            moves: AgentMoves::default(),
            stand_in: None,
            stand_in_next: AgentDecision(0),
            hand_over: None,
            review: None,
            across: None,
            at: At::Playing,
            seq: 0,
            replay,
            stop: Arc::default(),
            screens: Default::default(),
            names: crate::script::Names::default(),
            events: Vec::new(),
            said: Vec::new(),
            pending_revealed: Vec::new(),
            revealed: Vec::new(),
            paused: Vec::new(),
            hurt_by: [None; 2],
            exiled_this_turn: (0, Vec::new()),
            before_cast: None,
            undo: VecDeque::new(),
            undo_dropped: 0,
            passing: None,
            passes_on: None,
            flip_winner,
            chance: Chance::default(),
            prompt: None,
            run: None,
            printings: Printings::default(),
        }
    }

    /// The next view as the game plays on to the human's next decision or the end: as a step
    /// of the turn begins, before each of the agent's decisions, at the human's decision, and
    /// at the end. None while the human's decision is open, until they answer it, and once
    /// the end was shown. With the stop flag set, the agent's next decision is not made: the
    /// game shows that it stopped.
    pub fn next_view(&mut self) -> Option<PlayerView> {
        match &self.at {
            At::Human(..) | At::Over { .. } | At::Stopped => return None,
            At::Agent(_) if self.stop.load(Ordering::Relaxed) => self.at = At::Stopped,
            At::Agent(d) => {
                let started = Instant::now();
                let kind = d.kind.into();
                let (c, candidates) = on_board!(&mut self.board, b => {
                    let obs = observe(&b.state, &self.table, &mut b.scratch, d.decider);
                    let d = d.relayout();
                    let labels = crate::protocol::candidate_labels(&self.table, obs, &d)
                        .iter()
                        .map(|label| crate::ai::english().format(label))
                        .collect();
                    let stop = Some(Arc::clone(&self.stop));
                    let agent = &mut self.agent;
                    let next = self.agent_next;
                    let c = vellum_search::stop::while_stoppable(stop, || {
                        agent.choose(obs, &d, next)
                    });
                    (c, labels)
                });
                // A search stopped part way returns a move that depends on when it stopped,
                // which a replay could not find again, so the game stops without playing it.
                if self.stop.load(Ordering::Relaxed) {
                    self.at = At::Stopped;
                    return Some(self.view());
                }
                self.note_agent_move(kind, candidates, c, started);
                self.agent_decides(c);
                self.play_on(false);
            }
            At::Playing => self.play_on(false),
        }
        Some(self.view())
    }

    /// The human's open decision, if any.
    pub fn open(&self) -> Option<OpenDecision> {
        match &self.at {
            At::Human(id, open) => Some(OpenDecision {
                passes_on: self.passes_on.is_some(),
                ..OpenDecision::new(*id, open, self.cancellable(), self.undoable())
            }),
            _ => None,
        }
    }

    /// Keeps the agent's decision just made, with its search, and journals it.
    fn note_agent_move(
        &mut self,
        kind: crate::protocol::Kind,
        candidates: Vec<String>,
        c: Choice,
        started: Instant,
    ) {
        let search = match &self.board {
            Boards::Small(_) => Agent::<Small>::last_search(&*self.agent),
            Boards::Large(_) => Agent::<Large>::last_search(&*self.agent),
        }
        .map(SearchView::of);
        let turn = self.board.turn();
        let (ms, wall_ms) = ai::times(started);
        let (candidates, chosen) = match c {
            Choice::Index(index) => (candidates, index),
            Choice::Number(n) => (vec![n.to_string()], 0),
        };
        let m = AgentMove {
            log: self.replay.log.len(),
            turn: turn.number(),
            step: turn.step().into(),
            kind,
            candidates,
            chosen,
            ms,
            wall_ms,
            search,
        };
        journal::debug(
            "ai",
            m.candidates
                .get(usize::from(chosen))
                .cloned()
                .unwrap_or_default(),
            json!({
                "session": self.session.0,
                "log": m.log,
                "kind": m.kind,
                "candidates": m.candidates.len(),
                "ms": m.ms,
                "wallMs": m.wall_ms,
                "agent": self.replay.opponent,
                "rollouts": m.search.as_ref().map(|s| s.rollouts),
            }),
        );
        ai::keep(&self.moves, m);
    }

    /// The agent's latest decisions, shared: the session reads them for a report.
    pub fn agent_moves(&self) -> AgentMoves {
        Arc::clone(&self.moves)
    }

    fn agent_decides(&mut self, c: Choice) {
        let At::Agent(d) = self.at.clone() else {
            unreachable!("the agent decides at its decision");
        };
        self.apply(&d, c, ChoiceOrigin::Explicit);
        self.agent_next = self.agent_next.next();
        self.at = At::Playing;
    }

    /// Applies an answer to the human's open decision; [`Game::next_view`] plays on from it.
    /// A client's follow-up joins the answer before it only while a cast is in progress.
    pub fn choose(&mut self, answer: Answer) {
        self.answer_as(answer, answer.continuation && self.casting());
    }

    /// Applies `answer` to the human's open decision, as a `continuation` of their answer
    /// before it or as one of its own: a recorded answer, or a later pick of a prompt's run.
    fn answer_as(&mut self, answer: Answer, continuation: bool) {
        let At::Human(id, open) = self.at.clone() else {
            panic!("an answer is checked against the open decision");
        };
        debug_assert_eq!(id, answer.id, "an answer names the open decision");
        self.keep_undo_point(continuation);
        match open {
            Open::Decision(d) => {
                // A cast or an activation from priority can be taken back until it is paid for.
                let before = (d.kind == DecisionKind::Priority).then(|| BeforeCast {
                    state: self.undo.back().expect("a point just kept").state.clone(),
                    at: self.at.clone(),
                    answered: self.answered.clone(),
                    log: self.replay.log.len(),
                    stops: self.stops,
                    undo: self.undo_depth() - 1,
                    printings: self.printings.clone(),
                });
                let origin = if continuation {
                    ChoiceOrigin::Continuation
                } else {
                    ChoiceOrigin::Explicit
                };
                self.apply(&d, answer.choice, origin);
                if let Some(before) = before {
                    self.before_cast = self.casting().then_some(before);
                }
            }
            Open::Halt => self.replay.log.push(Entry::Halt),
        }
        self.answered = Some(self.board.stack());
        self.at = At::Playing;
    }

    /// Answers the human's open decision as the stand-in would, if there is one
    /// ([`Game::set_stand_in`]) and a decision is open; it goes on from a halt. Returns
    /// whether it answered.
    pub fn answer_by_stand_in(&mut self) -> bool {
        if self.hand_over.as_ref().is_some_and(|h| h()) {
            self.stand_in = None;
            self.hand_over = None;
        }
        let (At::Human(id, open), Some(stand_in)) = (self.at.clone(), self.stand_in.as_mut())
        else {
            return false;
        };
        let choice = match &open {
            Open::Decision(d) => on_board!(&mut self.board, b => {
                let d = without_floating(d.relayout());
                // These confirmations are for the human. A stand-in has only the one
                // ordinary payment choice and is not asked.
                if d.prompt.purpose == Purpose::Waterbend && d.len() == 1 {
                    Choice(0)
                } else {
                    crate::fault::before_decision();
                    let obs = observe(&b.state, &self.table, &mut b.scratch, self.human);
                    stand_in.choose(obs, &d, self.stand_in_next.take())
                }
            }),
            Open::Halt => Choice(0),
        };
        self.choose(Answer {
            id,
            choice,
            continuation: false,
        });
        true
    }

    /// Changes the human's priority stops from their open decision on, and returns the view
    /// again with the new setting. The setting applies to both seats: the state holds one
    /// profile.
    pub fn set_stops(&mut self, stops: StopsSetting) -> Result<PlayerView, SessionError> {
        if self.open().is_none() {
            return Err(SessionError::NotDeciding);
        }
        self.change_stops(stops);
        // Nothing happened since the previous view.
        self.events.clear();
        self.said.clear();
        Ok(self.draw())
    }

    /// The human concedes the active game. A concession is taken where the game waits on a
    /// decision, the human's or the agent's (before the agent thinks), which a replay finds
    /// again. A cast in progress is taken back first ([`Game::cancel`]). After a subgame
    /// concession, the next view resumes the suspended game.
    pub fn concede(&mut self) -> Option<PlayerView> {
        // A stopped game stands at the agent's decision it did not make, where a concession
        // is taken as at any agent decision: a session that closes stops its game, and the
        // human's concession still ends it.
        if !matches!(self.at, At::Agent(_) | At::Human(..) | At::Stopped) {
            return None;
        }
        if self.cancellable() {
            self.cancel().expect("a cancellable cast can be taken back");
            // That view is never sent: the end starts each screen over.
            self.screens = Default::default();
        }
        self.before_cast = None;
        on_board!(&mut self.board, b => vellum_engine::concede(&mut b.state, &self.table, &mut b.scratch, self.human));
        self.replay.log.push(Entry::Concede);
        if self.board.subgame_depth() > 0 {
            self.at = At::Playing;
            return Some(self.view());
        }
        let outcome = self.board.outcome().expect("a concession ends the game");
        self.at = At::Over {
            outcome,
            cause: Some(LossCause::Concede),
            hurt_by: None,
        };
        Some(self.view())
    }

    /// A flag that, once set, stops the game before the agent's next decision, or during it,
    /// when the agent's search ends early and its move is discarded (`vellum_search::stop`): the
    /// game in progress returns a stopped view, and no decision opens again. A session sets it when it
    /// is dropped, so an abandoned game stops thinking.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// The session this game is.
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// The record of the game so far.
    pub fn replay(&self) -> &ReplayFile {
        &self.replay
    }

    /// Records that the build at `commit` writes the game's replay from here on.
    pub(crate) fn set_commit(&mut self, commit: String) {
        self.replay.commit = Some(commit);
    }

    /// The game itself, for tests, while it is in [`Small`].
    ///
    /// # Panics
    ///
    /// If the game has been widened ([`Game::large`]).
    pub fn state(&self) -> &State {
        match &self.board {
            Boards::Small(b) => &b.state,
            Boards::Large(_) => panic!("the game has been widened into Large"),
        }
    }

    /// The game itself, for tests, once it has been widened into [`Large`].
    pub fn large(&self) -> Option<&State<Large>> {
        match &self.board {
            Boards::Small(_) => None,
            Boards::Large(b) => Some(&b.state),
        }
    }

    pub fn table(&self) -> &GameTable {
        &self.table
    }

    /// A hash of the game's position ([`State::canonical_hash`]), the same in either layout: a
    /// caller that sees it and the choice log unchanged knows the game has not moved.
    pub fn state_hash(&self) -> u64 {
        match &self.board {
            Boards::Small(b) => b.state.canonical_hash(),
            Boards::Large(b) => b.state.canonical_hash(),
        }
    }

    /// The engine's events the latest view reported, for tests.
    pub fn events(&self) -> Vec<Event<Large>> {
        self.events.iter().map(|e| e.event.clone()).collect()
    }

    fn change_stops(&mut self, stops: StopsSetting) {
        self.stops = stops;
        self.update_stops_profile();
        self.replay.log.push(Entry::Stops(stops));
    }

    fn decision_id(&self) -> DecisionId {
        DecisionId {
            session: self.session,
            seq: self.seq,
        }
    }
}
