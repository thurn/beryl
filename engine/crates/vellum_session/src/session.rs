//! `GameSession`: a [`Game`] on its own thread (architecture §19.2), so agents think without
//! blocking IPC. The human's answers arrive by [`GameSession::choose`]; views leave through
//! the callback the session was started with.
//!
//! A test that needs a game to be a function of its seed and its inputs plays it on the
//! calling thread instead ([`crate::Sessions::on_calling_thread`]): each command plays the game
//! on to the human's next decision before it returns, through the same code the thread runs.

use std::any::Any;
use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;
use vellum_search::Budget;
use vellum_threads::{Handle, spawn_named};

use crate::game::{Answer, Game, OpenDecision};
use crate::ipc::ChooseRequest;
use crate::ledger::{FinishedGame, Ledger};
use crate::prompt::{ClickReply, ClickRequest};
use crate::protocol::{DecisionId, PlayerView, SessionId, Status, StopsSetting};
use crate::sessions::LatestReplay;
use crate::writer::ReplayWriter;
use crate::{SessionError, fault, journal};

/// A game against an agent, running on its own thread or on the caller's. Dropping it detaches
/// the view stream and stops play at the next decision, where any pending concession is taken.
pub(crate) struct GameSession {
    driver: Driver,
    /// The human's open decision, as the game last emitted it; none once it is answered.
    open: Arc<Mutex<Option<OpenDecision>>>,
    /// The game's stop flag ([`Game::stop_flag`]).
    stop: Arc<AtomicBool>,
    detached: Arc<AtomicBool>,
    /// Set when the human requests a concession, which the game takes at the next decision
    /// even while it plays on without them.
    conceded: Arc<AtomicBool>,
    /// The game's thread, if it plays on one.
    thread: Option<Handle<()>>,
    /// The writer of the game's replay file, if it has one, which dropping the session flushes.
    writer: Option<ReplayWriter>,
}

/// The thread of a game that no longer has a screen ([`GameSession::retire`]), which may still
/// be saving a conceded game's result, and its stop flag, so that a closing session can stop
/// and join it.
pub(crate) struct Retired {
    stop: Arc<AtomicBool>,
    thread: Handle<()>,
}

impl Retired {
    /// Whether the thread has ended.
    pub(crate) fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops the game and waits for its thread to end. A search in progress ends within one
    /// of its iterations (`vellum_search::stop`), and a requested concession is still taken and
    /// saved before the thread ends.
    pub(crate) fn join(self) {
        self.stop.store(true, Ordering::Relaxed);
        // The thread catches its game's panic itself, so joining it never fails.
        let _ = self.thread.join();
    }
}

/// Where the game plays.
enum Driver {
    /// On its own thread, which takes each command from this channel.
    Thread(Sender<Command>),
    /// On the thread that sends each command: the command plays the game on to the human's next
    /// decision, emitting every view on the way, before the call returns. None once the game
    /// has ended, as a thread's channel closes.
    Inline(Box<Mutex<Option<Play<Emit>>>>),
}

type Emit = Box<dyn FnMut(PlayerView) + Send>;

/// Where a game stands, for a caller that watches for one that no longer moves
/// ([`crate::Sessions::progress`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The game's position ([`Game::state_hash`]).
    pub state: u64,
    /// How many entries the replay's choice log holds: one per answered decision, halt and
    /// change of stops.
    pub decisions: usize,
    /// How many of the engine's default budgets the game has passed ([`Game::stalls`]): a
    /// stall the session reported while the game went on under the player's limits.
    pub stalls: usize,
}

enum Command {
    Choose(Answer),
    Click(ClickRequest, Sender<Result<ClickReply, SessionError>>),
    SetStops(StopsSetting),
    Cancel,
    Undo,
    /// Pass on to the human's next stop, beginning with this pass.
    PassOn(Answer),
    /// Have an agent searching with this budget answer the human's open decision.
    Delegate(Budget),
    /// Start this combo shortcut of the open decision, for this many iterations.
    Combo(u16, u32),
    /// Wakes the thread waiting on the human to take their concession.
    Concede,
}

/// What a game thread calls with its session after it caught a panic that ended its game.
/// A game that ends any other way (it is over, replaced, conceded or detached) never calls it.
pub(crate) type Stopped = Box<dyn FnOnce(SessionId) + Send>;

/// What a game thread calls once with the path of the game's replay file, after the game is
/// over and its final replay has been written there ([`crate::Sessions::with_finished`]).
pub(crate) type Finished = Box<dyn FnOnce(&Path) + Send>;

/// The message a panic was raised with, for the journal.
fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_owned())
}

/// The name of the thread each game plays on.
pub const THREAD: &str = "game session";

impl GameSession {
    /// Starts `game`. `emit` receives every view of the human's as the game plays
    /// ([`Game::next_view`]), beginning with `first`, the view where the game already stands,
    /// if given (a resumed game's); the replay file at `replay`, if any, is rewritten before
    /// each view at which the human decides or the game ends (on a writer thread of the game's
    /// own, see [`crate::writer`]), and so is `latest`, if given.
    /// `finished`, if given, is called with that file's path once the game is over and the
    /// file holds its end.
    /// The game plays on a thread of its own, or with `inline` on the calling thread, which
    /// this call plays to the human's first decision.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start(
        game: Game,
        first: Option<PlayerView>,
        replay: Option<PathBuf>,
        latest: Option<LatestReplay>,
        ledger: Option<Arc<Ledger>>,
        finished: Option<Finished>,
        stopped: Stopped,
        inline: bool,
        emit: impl FnMut(PlayerView) + Send + 'static,
    ) -> GameSession {
        let stop = game.stop_flag();
        let open = Arc::new(Mutex::new(None));
        let conceded = Arc::new(AtomicBool::new(false));
        let detached = Arc::new(AtomicBool::new(false));
        // Each game has its own writer: a conceded game can still be saving its end after the
        // next game starts.
        let writer = replay.as_ref().map(|_| ReplayWriter::start());
        let shared = Shared {
            writer: writer.clone(),
            open: Arc::clone(&open),
            conceded: Arc::clone(&conceded),
            detached: Arc::clone(&detached),
            latest,
            ledger,
            finished: Cell::new(finished),
        };
        let session = game.session();
        let mut thread = None;
        let driver = if inline {
            // A panic reaches the caller, which is a test that wants to see it: the game is
            // not forgotten and `stopped` is not called.
            drop(stopped);
            let emit: Emit = Box::new(emit);
            let mut play = Play {
                game,
                shared,
                replay,
                emit,
            };
            let playing = match play.begin(first) {
                Some(end) => {
                    ended(session, end);
                    None
                }
                None => Some(play),
            };
            Driver::Inline(Box::new(Mutex::new(playing)))
        } else {
            let (commands, received) = channel();
            let faults = fault::Armed::take();
            thread = Some(spawn_named(THREAD, move || {
                let play = Play {
                    game,
                    shared,
                    replay,
                    emit,
                };
                // A panic must not end the thread unseen: the session forgets the dead
                // game and tells its caller, who can resume the game from its saved file.
                let played = panic::catch_unwind(AssertUnwindSafe(|| {
                    faults.arm_here();
                    run(play, first, &received)
                }));
                let end = played.unwrap_or_else(|payload| {
                    journal::error(
                        "session",
                        "the game stopped: its thread panicked",
                        json!({ "session": session.0, "panic": panic_message(&*payload) }),
                    );
                    stopped(session);
                    "panicked"
                });
                ended(session, end);
            }));
            Driver::Thread(commands)
        };
        GameSession {
            driver,
            open,
            stop,
            detached,
            conceded,
            thread,
            writer,
        }
    }

    /// Lets the game go, as dropping it does, and returns its thread, if it plays on one, for
    /// the session to join when it closes.
    pub(crate) fn retire(mut self) -> Option<Retired> {
        let thread = self.thread.take()?;
        let stop = Arc::clone(&self.stop);
        drop(self);
        Some(Retired { stop, thread })
    }

    /// Hands `command` to the game: down the thread's channel, or played at once on this thread.
    fn send(&self, command: Command) -> Result<(), SessionError> {
        match &self.driver {
            Driver::Thread(commands) => commands.send(command).map_err(|_| SessionError::Ended),
            Driver::Inline(play) => {
                let mut play = play.lock().unwrap_or_else(PoisonError::into_inner);
                let playing = play.as_mut().ok_or(SessionError::Ended)?;
                if let Some(end) = playing.command(command) {
                    ended(playing.game.session(), end);
                    *play = None;
                }
                Ok(())
            }
        }
    }

    /// Where a game played on the calling thread stands: none for one on its own thread, whose
    /// position this thread cannot read without waiting on it, or once the game has ended.
    pub(crate) fn progress(&self) -> Option<Progress> {
        let Driver::Inline(play) = &self.driver else {
            return None;
        };
        let play = play.lock().unwrap_or_else(PoisonError::into_inner);
        let game = &play.as_ref()?.game;
        Some(Progress {
            state: game.state_hash(),
            decisions: game.replay().log.len(),
            stalls: game.stalls().len(),
        })
    }

    /// Answers the human's open decision `id` with its candidate `index`. On its own thread
    /// the game takes it later; the next view arrives through `emit`.
    pub(crate) fn choose(&self, request: ChooseRequest) -> Result<(), SessionError> {
        let answer = {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = open
                .ok_or(SessionError::NotDeciding)?
                .answer(request.decision, request.index)?;
            *open = None;
            answer
        };
        let answer = if request.continuation == Some(true) {
            answer.as_continuation()
        } else {
            answer
        };
        self.send(Command::Choose(answer))
    }

    /// Takes a click on the prompt of the human's open decision ([`Game::click`]) and returns
    /// the prompt's state after it. A click that answers closes the decision, and the next
    /// view arrives through `emit`.
    pub(crate) fn click(&self, request: ClickRequest) -> Result<ClickReply, SessionError> {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ok_or(SessionError::NotDeciding)?
            .answer(request.decision, crate::CandidateIndex(0))?;
        let (reply, received) = channel();
        self.send(Command::Click(request, reply))?;
        received.recv().map_err(|_| SessionError::Ended)?
    }

    /// Takes back the cast the human's open decision `id` is part of ([`Game::cancel`]). The
    /// view of their priority again arrives through `emit`.
    pub(crate) fn cancel(&self, id: DecisionId) -> Result<(), SessionError> {
        {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.ok_or(SessionError::NotDeciding)?.cancel(id)?;
            *open = None;
        }
        self.send(Command::Cancel)
    }

    /// Takes back the human's latest answer from their open decision `id` ([`Game::undo`]).
    /// The view of the decision it answered arrives through `emit`.
    pub(crate) fn undo(&self, id: DecisionId) -> Result<(), SessionError> {
        {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.ok_or(SessionError::NotDeciding)?.undo(id)?;
            *open = None;
        }
        self.send(Command::Undo)
    }

    /// Starts the combo shortcut `offer` of the human's open decision `id`, for `count`
    /// iterations where the offer lets the human choose ([`Game::combo`]). The views of the
    /// run arrive through `emit`.
    pub(crate) fn combo(&self, id: DecisionId, offer: u16, count: u32) -> Result<(), SessionError> {
        {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.ok_or(SessionError::NotDeciding)?.combo(id, offer)?;
            *open = None;
        }
        self.send(Command::Combo(offer, count))
    }

    /// Passes on from the human's open decision `id` to their next stop ([`Game::pass_on`]).
    /// The next view arrives through `emit`.
    pub(crate) fn pass_on(&self, id: DecisionId) -> Result<(), SessionError> {
        let answer = {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = open.ok_or(SessionError::NotDeciding)?.pass_on(id)?;
            *open = None;
            answer
        };
        self.send(Command::PassOn(answer))
    }

    /// Has an agent searching with `budget` answer the human's open decision `id` for them
    /// ([`Game::delegate`]). The next view arrives through `emit`.
    pub(crate) fn delegate(&self, id: DecisionId, budget: Budget) -> Result<(), SessionError> {
        {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.ok_or(SessionError::NotDeciding)?
                .answer(id, crate::CandidateIndex(0))?;
            *open = None;
        }
        self.send(Command::Delegate(budget))
    }

    /// Changes the human's priority stops. It takes effect at their next decision, or at the
    /// open one, whose view is emitted again with the new setting.
    pub(crate) fn set_stops(&self, stops: StopsSetting) -> Result<(), SessionError> {
        self.send(Command::SetStops(stops))
    }

    /// The human concedes ([`Game::concede`]). The view of the game's end arrives through
    /// `emit` at the next decision, theirs or before the agent's next one.
    pub(crate) fn concede(&self) -> Result<(), SessionError> {
        self.conceded.store(true, Ordering::Relaxed);
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.send(Command::Concede)
    }
}

/// Journals why game `session` stopped playing.
fn ended(session: SessionId, why: &'static str) {
    journal::info(
        "session",
        "thread ended",
        json!({ "session": session.0, "why": why }),
    );
}

/// What the session shares with its game.
struct Shared {
    open: Arc<Mutex<Option<OpenDecision>>>,
    conceded: Arc<AtomicBool>,
    detached: Arc<AtomicBool>,
    latest: Option<LatestReplay>,
    ledger: Option<Arc<Ledger>>,
    /// Writes the replay file, if the game has one.
    writer: Option<ReplayWriter>,
    /// Taken at the first view of the game's end, so that it is called once.
    finished: Cell<Option<Finished>>,
}

impl Drop for GameSession {
    fn drop(&mut self) {
        self.detached.store(true, Ordering::Relaxed);
        // Starting another game can follow the concede command before it reaches this thread.
        // Let the thread save that game's result even after its UI has moved on.
        let conceded = self.conceded.load(Ordering::Relaxed);
        if !conceded {
            self.stop.store(true, Ordering::Relaxed);
        }
        if let Some(writer) = &self.writer {
            // The game can still be preparing a view, even its first view on resume. Refuse
            // new saves before flushing the decisions it already submitted.
            if !conceded {
                writer.seal();
            }
            writer.flush();
        }
    }
}

/// The session thread: plays and emits each view, then waits for the human (or has the
/// stand-in answer). Commands are taken only while the human decides, so a stops change lands
/// at a definite point of the choice log. Returns why it ended, for the journal.
fn run<E: FnMut(PlayerView)>(
    mut play: Play<E>,
    first: Option<PlayerView>,
    commands: &Receiver<Command>,
) -> &'static str {
    if let Some(end) = play.begin(first) {
        return end;
    }
    loop {
        let Ok(command) = commands.recv() else {
            return "closed";
        };
        if let Some(end) = play.command(command) {
            return end;
        }
    }
}

/// A game being played and where its views go, on whichever thread plays it. Each of its
/// functions returns why the game ended, or none when it waits on the human.
struct Play<E> {
    game: Game,
    shared: Shared,
    replay: Option<PathBuf>,
    emit: E,
}

impl<E> Drop for Play<E> {
    /// However the game stops playing (it is over, conceded, replaced, detached, stopped or
    /// panicked), its newest replay is written before its thread ends.
    fn drop(&mut self) {
        if let Some(writer) = &self.shared.writer {
            writer.flush();
        }
    }
}

impl<E: FnMut(PlayerView)> Play<E> {
    fn publish(&mut self, view: PlayerView, reopen: bool) -> bool {
        let replay = self.replay.as_deref();
        publish_view(
            &mut self.game,
            view,
            reopen,
            &self.shared,
            replay,
            &mut self.emit,
        )
    }

    /// Emits `first`, if given, and plays on to the human's first decision.
    fn begin(&mut self, first: Option<PlayerView>) -> Option<&'static str> {
        if let Some(view) = first
            && self.publish(view, true)
        {
            return Some("replaced");
        }
        self.play_on()
    }

    /// Plays and emits each view up to a decision of the human's that the stand-in, if any,
    /// does not answer for them.
    fn play_on(&mut self) -> Option<&'static str> {
        loop {
            while let Some(view) = self.game.next_view() {
                if self.publish(view, true) {
                    return Some("replaced");
                }
                // The game plays on without the human: it takes their concession before the
                // agent's next decision.
                if let Some(end) = self.concession() {
                    return Some(end);
                }
            }
            if self.game.open().is_none() {
                // The game is over, or stopped.
                return Some("over");
            }
            if !self.game.answer_by_stand_in() {
                return None;
            }
        }
    }

    /// Takes a requested concession, if any, and emits its view. Returns why the game ended,
    /// if it did.
    fn concession(&mut self) -> Option<&'static str> {
        let view = take_concession(&mut self.game, &self.shared)?;
        let over = ends(&view);
        if self.publish(view, false) {
            return Some("replaced");
        }
        over.then_some("conceded")
    }

    /// Takes one of the human's commands while they decide, and plays on from it.
    fn command(&mut self, command: Command) -> Option<&'static str> {
        let game = &mut self.game;
        let shown = match command {
            // A click that answers its prompt plays the game on.
            Command::Click(request, to) => {
                click(game, &self.shared, request, &to);
                None
            }
            // The session checked the answer against the open decision, which only the game's
            // own player changes.
            Command::Choose(answer) => {
                game.choose(answer);
                None
            }
            Command::PassOn(answer) => {
                game.pass_on(answer);
                None
            }
            // The session checked that the open decision offers it.
            Command::Combo(offer, count) => game
                .combo(offer, count)
                .err()
                .map(|e| {
                    refused(&e);
                    // Nothing happened: the decision is shown again.
                    game.redraw()
                })
                .map(|v| (v, true)),
            // The session checked that the decision is open, so only an agent that cannot be
            // made refuses, and the decision is shown again for the human to answer.
            Command::Delegate(budget) => game.delegate(budget).err().map(|refusal| {
                let (e, view) = *refusal;
                refused(&e);
                (view, true)
            }),
            // The session checked that the open decision can go back.
            Command::Undo => game.undo().map_err(|e| refused(&e)).ok().map(|v| (v, true)),
            Command::Cancel => game
                .cancel()
                .map_err(|e| refused(&e))
                .ok()
                .map(|v| (v, true)),
            Command::Concede => {
                if let Some(end) = self.concession() {
                    return Some(end);
                }
                None
            }
            Command::SetStops(stops) => (game.set_stops(stops))
                .map_err(|e| refused(&e))
                .ok()
                .map(|v| (v, false)),
        };
        if let Some((view, reopen)) = shown
            && self.publish(view, reopen)
        {
            return Some("replaced");
        }
        // At a decision still open, the game shows no next view and the stand-in, if any,
        // answers it.
        self.play_on()
    }
}

/// Sends the game's view and reports whether the session was replaced. A stops change can
/// re-emit an already answered decision, so only play may reopen it.
fn publish_view(
    game: &mut Game,
    view: PlayerView,
    reopen: bool,
    shared: &Shared,
    replay: Option<&Path>,
    emit: &mut impl FnMut(PlayerView),
) -> bool {
    let open = game.open();
    let over = matches!(view.status, Status::Over { .. });
    let decides = open.is_some() || over;
    let mut completion = shared.ledger.as_ref().and_then(|ledger| {
        let finished = FinishedGame::new(replay, game.replay(), &view)?;
        Some((Arc::clone(ledger), finished))
    });
    let mut replay_saved = replay.is_none();
    if let Some(path) = replay
        && let Some(writer) = &shared.writer
        && decides
    {
        // The writer thread writes the file while the view goes out, so the file on disk can
        // be a decision behind until the next flush (see `crate::writer`).
        let submitted = match game.replay().to_bytes() {
            Ok(bytes) => writer.submit(path, bytes, completion.take()),
            Err(e) => {
                journal::write_failed("replay", &e);
                false
            }
        };
        if over {
            replay_saved = submitted && writer.flush();
        }
    }
    if let Some(latest) = &shared.latest
        && decides
    {
        *latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(game.replay().clone());
    }
    // The writer records games with replays once their final replay is in place. A session
    // with no replay directory can record the result here.
    if over && replay_saved {
        if let Some((ledger, game)) = completion {
            ledger.record_end(&game);
        }
        if let Some(path) = replay
            && let Some(finished) = shared.finished.take()
        {
            finished(path);
        }
    }
    journal::debug("view", view_kind(&view), view_summary(game, &view));
    // A pending concession closes the current decision.
    if reopen && open.is_some() && !shared.conceded.load(Ordering::Relaxed) {
        *shared.open.lock().unwrap_or_else(PoisonError::into_inner) = open;
    }
    if shared.detached.load(Ordering::Relaxed) {
        return !shared.conceded.load(Ordering::Relaxed);
    }
    game.publish_review(&view);
    game.publish_across();
    emit(view);
    false
}

/// Applies a requested concession once. A subgame concession leaves the session running, and
/// so does one that takes the human out of a game of more than two, which goes on without
/// them while they watch. The queued wake-up can arrive after the thread has already handled
/// the request.
fn take_concession(game: &mut Game, shared: &Shared) -> Option<PlayerView> {
    if !shared.conceded.load(Ordering::Relaxed) {
        return None;
    }
    let view = game.concede()?;
    if !ends(&view) {
        shared.conceded.store(false, Ordering::Relaxed);
    }
    Some(view)
}

/// Whether a concession's view ends the session: the game is over, or it stopped as the human
/// watching it after they left conceded again.
fn ends(view: &PlayerView) -> bool {
    matches!(view.status, Status::Over { .. } | Status::Stopped)
}

/// Takes a click on the game's open prompt and tells its sender what it did. A click that
/// answers the prompt closes the decision, and the game then plays on.
fn click(
    game: &mut Game,
    shared: &Shared,
    request: ClickRequest,
    response: &Sender<Result<ClickReply, SessionError>>,
) {
    let clicked = game.click(request);
    if matches!(clicked, Ok(ClickReply::Answered)) {
        // The decision is closed before the click's sender hears so.
        *shared.open.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
    let _ = response.send(clicked);
}

/// A command the session accepted that the game then refused: the two disagree on what is open.
fn refused(e: &SessionError) {
    journal::error(
        "session",
        format!("the game refused a command: {e}"),
        json!(e),
    );
}

fn view_kind(view: &PlayerView) -> &'static str {
    match view.status {
        Status::Deciding { .. } => "deciding",
        Status::Thinking => "thinking",
        Status::Playing => "playing",
        Status::Free => "free",
        Status::Stopped => "stopped",
        Status::Over { .. } => "over",
    }
}

/// Where a view stands, in a line of the journal: enough to find it in the replay.
fn view_summary(game: &Game, view: &PlayerView) -> serde_json::Value {
    let mut summary = json!({
        "session": game.session().0,
        "log": game.replay().log.len(),
        "turn": view.turn.number,
        "step": view.turn.step,
        "events": view.events.len(),
        "stack": view.stack.len(),
    });
    if let Status::Deciding { decision } = &view.status {
        summary["decision"] = json!(decision.id.seq);
        summary["kind"] = json!(decision.kind);
        summary["candidates"] = json!(decision.candidates.len());
    }
    if view.undone {
        summary["undone"] = json!(true);
    }
    summary
}
