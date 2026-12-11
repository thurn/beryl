//! `Sessions`: the games a process runs, one at a time (decision D12). It numbers sessions,
//! turns the UI's start request into a game, names replay files, and refuses commands for a
//! session that is no longer in progress. The app's commands and the CLI's fixture recorder
//! both drive games through it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use vellum_engine::{CardTable, Seat};
use vellum_messages::Msg;
use vellum_search::Budget;

use crate::ai::{self, AgentMove, AgentMoves};
use crate::fair::{self, Fairness};
use crate::game::Game;
use crate::ipc::ChooseRequest;
use crate::ledger::Ledger;
use crate::perturb::Deal;
use crate::prompt::{ClickReply, ClickRequest};
use crate::protocol::{CandidateIndex, DecisionId, PlayerView, SessionId, Status, StopsSetting};
use crate::replay::ReplayFile;
use crate::session::{GameSession, Retired};
mod combos;
mod deck_choice;
mod resume;

pub use deck_choice::{start_commander, start_game, start_match, start_table};

pub use resume::{Resumed, check_resume, newest_save};

use crate::{
    GameUpdate, HandOver, Prepared, SessionError, SessionIds, StartGame, StartRequest, bugs,
    journal,
};

/// The game the UI's request starts: the decks it names against the agent it names, in each
/// of the opponents' seats, the human in seat 0 under the smart stops.
///
/// A Commander request (`StartRequest::format`) seats the human with `deck` and the other
/// Commander decks of `DECKS` in the AI seats ([`start_commander`]). A format the deck is not
/// built for is refused.
fn requested_game(request: &StartRequest) -> Result<StartGame, SessionError> {
    let opponent = match request.work {
        Some(work) if request.agent == vellum_search::CHAMPION => vellum_search::champion_at(work),
        _ => request.agent.clone(),
    };
    if let Some(format) = &request.format
        && !(vellum_protocol::DECKS.iter())
            .any(|choice| choice.key == request.deck && choice.format == Some(format.as_str()))
    {
        return Err(SessionError::Deck {
            reason: Msg::error_cause(format!("no {format} deck is named {:?}", request.deck)),
        });
    }
    let seed = request.seed.map_or_else(clock_seed, u64::from);
    if request.format.as_deref() == Some(vellum_protocol::COMMANDER_FORMAT) {
        // The default of 3 opponents is the start screen's; a request naming none is a duel.
        return start_commander(
            &request.deck,
            request.opponents.unwrap_or(1),
            &opponent,
            seed,
        );
    }
    start_table(
        &request.deck,
        request.opponent_deck.as_deref(),
        request.opponents.unwrap_or(1),
        &opponent,
        seed,
    )
}

type Emit = dyn Fn(GameUpdate) + Send + Sync;

/// What [`Sessions::with_stopped`] registers.
type OnStopped = dyn Fn(SessionId) + Send + Sync;

/// What [`Sessions::with_moves`] registers.
type OnMoves = dyn Fn(SessionId, &AgentMove) + Send + Sync;

/// What [`Sessions::with_finished`] registers.
type OnFinished = dyn Fn(&Path) + Send + Sync;

/// What [`Sessions::with_started`] registers.
type OnStarted = dyn Fn(SessionId, Option<&Path>, bool) + Send + Sync;

/// The game in progress, if any, and every view it emits, sent to one callback.
pub struct Sessions {
    /// The cards every game in these sessions is played with.
    cards: &'static CardTable,
    /// Where replay files go, if anywhere.
    replays: Option<PathBuf>,
    pub(crate) ledger: Option<Arc<Ledger>>,
    emit: Arc<Emit>,
    /// Where each game's views as the seat across the table sees them go, if anywhere.
    across: Option<Arc<Emit>>,
    ids: SessionIds,
    /// Shared with each game thread, which holds it weakly, so that a game whose thread
    /// panicked can forget itself ([`Sessions::forget`]).
    current: Arc<Mutex<Current>>,
    /// Called with a game's session after its thread caught a panic ([`Sessions::with_stopped`]).
    stopped: Option<Arc<OnStopped>>,
    /// Called with each of the agent's decisions as a game records it ([`Sessions::with_moves`]).
    on_moves: Option<Arc<OnMoves>>,
    /// Called with a game's replay file once the game is over ([`Sessions::with_finished`]).
    finished: Option<Arc<OnFinished>>,
    /// Called with a game's session, replay path and whether it was resumed
    /// ([`Sessions::with_started`]).
    on_started: Option<Arc<OnStarted>>,
    /// The latest view emitted, of whichever game emitted last.
    latest: Arc<Mutex<Option<GameUpdate>>>,
    budget: Budget,
    /// Each game plays on the thread that sends its commands rather than on its own
    /// ([`Sessions::on_calling_thread`]).
    inline: bool,
    /// The combo shortcuts games may offer ([`Sessions::with_combos`]).
    combos: &'static [&'static vellum_card::ComboDef],
}

/// The replay file path of the game most recently launched, read without waiting by a panic hook.
static CURRENT_REPLAY: Mutex<Option<PathBuf>> = Mutex::new(None);

/// A game's replay as of its latest decision, which a bug report copies.
pub(crate) type LatestReplay = Arc<Mutex<Option<ReplayFile>>>;

#[derive(Default)]
struct Current {
    game: Option<(SessionId, GameSession)>,
    /// The replay of the game in progress, if it was dealt from a seed: a prepared game has
    /// none that could reproduce it.
    replay: Option<LatestReplay>,
    /// The agent's latest decisions in the game in progress ([`crate::ai`]).
    moves: Option<AgentMoves>,
    /// The game [`Sessions::forget`] forgot, if no game started since: a command for it is
    /// refused as [`SessionError::Ended`] rather than as a stale session.
    forgotten: Option<SessionId>,
    /// The threads of games replaced or forgotten that may still run: a conceded game's
    /// thread plays on to save its result. [`Sessions::close`] joins them.
    retired: Vec<Retired>,
}

impl Current {
    /// Forgets the game of `session` if it is the current one; see [`Sessions::forget`].
    fn forget(&mut self, session: SessionId) {
        if self.game.as_ref().is_some_and(|(s, _)| *s == session) {
            self.retire();
            self.forgotten = Some(session);
            journal::info("session", "game forgotten", json!({ "session": session.0 }));
        }
    }

    /// Lets the game in progress go, keeping its thread for [`Sessions::close`] to join, and
    /// lets go of the threads of games retired before that have ended.
    fn retire(&mut self) {
        self.retired.retain(|thread| !thread.is_finished());
        if let Some((_, game)) = self.game.take() {
            *CURRENT_REPLAY
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
            self.retired.extend(game.retire());
        }
    }
}

impl Sessions {
    /// The replay file path of the game currently in progress, if any, read without waiting on
    /// the lock (for a panic hook). Returns `None` when no replay is active or another thread
    /// holds the lock.
    pub fn current_replay_nowait() -> Option<PathBuf> {
        let guard = match CURRENT_REPLAY.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        guard.clone()
    }
    /// Sessions that play games with `cards`, write each game's replay into `replays`, if
    /// given, and send every view to `emit`.
    pub fn new(
        cards: &'static CardTable,
        replays: Option<PathBuf>,
        emit: impl Fn(GameUpdate) + Send + Sync + 'static,
    ) -> Sessions {
        Sessions {
            cards,
            replays,
            ledger: None,
            emit: Arc::new(emit),
            across: None,
            ids: SessionIds::default(),
            current: Arc::default(),
            stopped: None,
            on_moves: None,
            finished: None,
            on_started: None,
            latest: Arc::default(),
            budget: Budget::DEFAULT,
            inline: false,
            combos: &[],
        }
    }

    /// The cards these sessions' games are played with.
    #[must_use]
    pub fn cards(&self) -> &'static CardTable {
        self.cards
    }

    /// Use these numbers for other sessions sending updates to the same receiver.
    pub fn session_ids(&self) -> SessionIds {
        self.ids.clone()
    }

    /// Uses `budget` for agents in new and resumed games.
    #[must_use]
    pub fn with_budget(mut self, budget: Budget) -> Self {
        self.budget = budget;
        self
    }

    /// Plays each game on the thread that starts it and sends its commands, in place of a
    /// thread of its own: a start, and each of the human's commands, plays the game on to the
    /// human's next decision, emitting every view on the way, before it returns. With a budget
    /// that searches on the caller's thread (`Budget::parallel` false), a game is then a
    /// function of its seed and the commands sent, for a test that must repeat a run exactly.
    #[must_use]
    pub fn on_calling_thread(mut self) -> Self {
        self.inline = true;
        self
    }

    /// Where the game in progress stands, when it plays on the calling thread
    /// ([`Sessions::on_calling_thread`]): none for a game on its own thread, or with no game
    /// in progress or once it has ended.
    pub fn progress(&self) -> Option<crate::Progress> {
        self.lock().game.as_ref()?.1.progress()
    }

    /// Also sends `across` each game's view of every update as the seat across the table from
    /// the human sees it, just before the human's view of the same update: how a UI fixture is
    /// recorded from the other seat. Not for a review game, which draws that seat's views
    /// itself.
    #[must_use]
    pub fn with_across(mut self, across: impl Fn(GameUpdate) + Send + Sync + 'static) -> Self {
        self.across = Some(Arc::new(across));
        self
    }

    /// Calls `stopped` with a game's session when the game's thread panics, after the thread
    /// caught the panic, journaled it and forgot the game ([`Sessions::forget`]). It runs on
    /// the game thread. A game that ends because it is over, replaced, conceded or detached
    /// never calls it.
    #[must_use]
    pub fn with_stopped(mut self, stopped: impl Fn(SessionId) + Send + Sync + 'static) -> Self {
        self.stopped = Some(Arc::new(stopped));
        self
    }

    /// Calls `on_moves` with the game's session and each of the agent's decisions as the game
    /// records it, on the thread the game plays on: every decision of every game started or
    /// resumed from now on, where the session keeps only the latest few hundred for a report.
    #[must_use]
    pub fn with_moves(
        mut self,
        on_moves: impl Fn(SessionId, &AgentMove) + Send + Sync + 'static,
    ) -> Self {
        self.on_moves = Some(Arc::new(on_moves));
        self
    }

    /// Forgets the game of `session` if it is still the game in progress: its commands are
    /// refused as [`SessionError::Ended`], and [`Sessions::resume_latest`] resumes the newest
    /// saved game rather than returning it. A game thread that panicked calls this.
    pub fn forget(&self, session: SessionId) {
        self.lock().forget(session);
    }

    /// Records completed human games at `path`. Prepared games and fixture stand-ins are
    /// excluded. The app enables this for its sessions.
    #[must_use]
    pub fn with_ledger(mut self, path: PathBuf) -> Self {
        self.ledger = Some(Arc::new(Ledger::new(path)));
        self
    }

    /// Calls `finished` with the path of a game's replay file once, on the game's thread, when
    /// the game is over and its final replay has been written there. Only a game that saves
    /// its replay among these sessions' replays and that the human plays themselves is
    /// reported: not a prepared or review game, a game a stand-in plays, or a replay resumed
    /// from elsewhere (`Sessions::resume_replay`). A game that was already over when the app
    /// found it is not resumed, so it is not reported again.
    #[must_use]
    pub fn with_finished(mut self, finished: impl Fn(&Path) + Send + Sync + 'static) -> Self {
        self.finished = Some(Arc::new(finished));
        self
    }

    /// Calls `started` with a game's session, the path of its replay file (if it writes one),
    /// and whether it was resumed (`true` for [`Sessions::resume_latest`] or
    /// [`Sessions::resume_replay`], `false` for a new game) right before its thread starts
    /// emitting views.
    #[must_use]
    pub fn with_started(
        mut self,
        started: impl Fn(SessionId, Option<&Path>, bool) + Send + Sync + 'static,
    ) -> Self {
        self.on_started = Some(Arc::new(started));
        self
    }

    /// Starts the game the UI asked for, replacing any game in progress.
    /// A fair deal is searched for before the game in progress is replaced, which takes up to
    /// about 6 s on the Mac.
    pub fn start(&self, request: &StartRequest) -> Result<SessionId, SessionError> {
        let mut start = requested_game(request)?;
        if request.fair {
            start.seed = fair::fair_seed(self.cards, &start, Fairness::THIS_DEVICE)?;
        }
        self.start_game(&start, None)
    }

    /// Starts `start`, replacing any game in progress. A `stand_in` agent answers the human's
    /// decisions in their place (UI fixtures); their views are emitted all the same.
    pub fn start_game(
        &self,
        start: &StartGame,
        stand_in: Option<&str>,
    ) -> Result<SessionId, SessionError> {
        self.start_seeded(start, stand_in, None)
    }

    /// Starts `start` as [`Sessions::start_game`] does, with a `stand_in` agent answering the
    /// human's decisions until `hand_over` says so, after which the human answers their own (a
    /// UI fixture's clicks on a seeded game, made from its stop on).
    pub fn start_game_handing_over(
        &self,
        start: &StartGame,
        stand_in: &str,
        hand_over: HandOver,
    ) -> Result<SessionId, SessionError> {
        self.start_seeded(start, Some(stand_in), Some(hand_over))
    }

    fn start_seeded(
        &self,
        start: &StartGame,
        stand_in: Option<&str>,
        hand_over: Option<HandOver>,
    ) -> Result<SessionId, SessionError> {
        let replay = self.replay_path(start.seed);
        let about = json!({
            "seed": start.seed,
            "agents": start.agents.iter().map(|(seat, name)| (seat.get(), name)).collect::<Vec<_>>(),
            "human": start.human.map(Seat::get),
            "standIn": stand_in,
            "replay": replay,
        });
        self.launch(
            |session| {
                let mut game = Game::with_budget(self.cards, start, session, self.budget)?;
                if let Some(hand_over) = hand_over {
                    game.hand_over_when(hand_over);
                }
                Ok((game, None))
            },
            stand_in,
            replay,
            true,
            about,
        )
    }

    /// Starts a game from `prepared`, replacing any game in progress. It writes no replay,
    /// which could not reproduce it.
    pub fn start_prepared<L: Deal + Send + 'static>(
        &self,
        prepared: Prepared<L>,
    ) -> Result<SessionId, SessionError> {
        self.launch(
            |session| Ok((Game::prepared(prepared, session), None)),
            None,
            None,
            false,
            json!({ "prepared": true }),
        )
    }

    /// Starts a prepared game whose two seats are both played manually after setup.
    pub fn start_review(
        &self,
        prepared: Prepared,
        emit: crate::ReviewViews,
    ) -> Result<SessionId, SessionError> {
        self.launch(
            |session| {
                let mut game = Game::prepared(prepared, session);
                game.review(emit);
                Ok((game, None))
            },
            None,
            None,
            false,
            json!({ "review": true }),
        )
    }

    /// Resumes the game in the replay file at `path`, replacing any game in progress, as
    /// [`Sessions::resume_latest`] resumes the newest unfinished one, but whether or not it has ended. The
    /// game plays on without saving: the file is a copy, such as a bug report's `replay.json`,
    /// that the game must not change, and a game saved among the replays would be the newest one
    /// the next launch resumes.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or its game does not replay.
    pub fn resume_replay(&self, path: &Path) -> Result<SessionId, SessionError> {
        let file = ReplayFile::load(path, self.cards)?;
        self.resume_file(&file, path, None)
    }

    /// Resumes `file`, read from `path`, replacing any game in progress: it replays the record
    /// to where it ends ([`Game::from_replay`]), emits the view there and plays on, saving to
    /// `save` if given.
    fn resume_file(
        &self,
        file: &ReplayFile,
        path: &Path,
        save: Option<&Path>,
    ) -> Result<SessionId, SessionError> {
        let commit = build_commit();
        if file.commit.as_deref() != Some(commit) {
            journal::info(
                "session",
                "resuming a game another build wrote",
                json!({ "replay": path, "wrote": file.commit, "resumes": commit }),
            );
        }
        let about = json!({
            "seed": file.seed,
            "agents": file.agents,
            "human": file.human,
            "replay": path,
            "resumed": file.log.len(),
        });
        self.launch(
            |session| {
                let (cards, budget, combos) = (self.cards, self.budget, self.combos);
                let (game, view) =
                    Game::from_replay_with_combos(cards, file, session, budget, combos)?;
                Ok((game, Some(view)))
            },
            None,
            save.map(Path::to_owned),
            true,
            about,
        )
    }

    /// Starts a game, writing its replay file to `replay`, if given, and emitting first the
    /// view the game was built with, if any (a resumed game's). A `seeded` game keeps its
    /// latest replay for a bug report and records this build in it; a prepared game has none
    /// that would reproduce it.
    fn launch(
        &self,
        game: impl FnOnce(SessionId) -> Result<(Game, Option<PlayerView>), SessionError>,
        stand_in: Option<&str>,
        replay: Option<PathBuf>,
        seeded: bool,
        mut about: serde_json::Value,
    ) -> Result<SessionId, SessionError> {
        let mut current = self.lock();
        // Stop the old game before the new one can emit.
        if let Some((old, _)) = &current.game {
            journal::info("session", "game replaced", json!({ "session": old.0 }));
        }
        current.retire();
        current.replay = None;
        current.moves = None;
        current.forgotten = None;
        let session = self.ids.allocate();
        about["session"] = json!(session.0);
        let started = game(session).and_then(|(mut game, first)| {
            game.keep_combos(self.combos);
            about["combos"] = json!(game.combos().len());
            if let Some(across) = &self.across {
                let across = Arc::clone(across);
                game.watch_across(Box::new(move |view| across(GameUpdate { session, view })));
            }
            if let Some(name) = stand_in {
                game.set_stand_in_with_budget(name, self.budget)?;
            }
            if seeded {
                game.set_commit(build_commit().to_owned());
            }
            Ok((game, first))
        });
        let (game, first) = match started {
            Ok(game) => game,
            Err(e) => {
                about["error"] = json!(e.to_string());
                journal::warn("session", "game failed to start", about);
                return Err(e);
            }
        };
        journal::info("session", "game started", about);
        let moves = game.agent_moves();
        if let Some(on_moves) = self.on_moves.clone() {
            (moves.lock().unwrap_or_else(PoisonError::into_inner))
                .tell(Box::new(move |m| on_moves(session, m)));
        }
        let latest_replay = seeded.then(|| Arc::new(Mutex::new(Some(game.replay().clone()))));
        let emit = Arc::clone(&self.emit);
        let latest = Arc::clone(&self.latest);
        let ledger = if seeded && stand_in.is_none() && (first.is_none() || replay.is_some()) {
            self.ledger.clone()
        } else {
            None
        };
        // Weak, so that dropping these sessions still drops the game and stops its thread.
        let forget = Arc::downgrade(&self.current);
        let stopped = self.stopped.clone();
        let finished = match (&self.finished, &replay) {
            (Some(finished), Some(_)) if seeded && stand_in.is_none() => {
                let finished = Arc::clone(finished);
                Some(Box::new(move |path: &Path| finished(path)) as crate::session::Finished)
            }
            _ => None,
        };
        if let Some(on_started) = &self.on_started {
            on_started(session, replay.as_deref(), first.is_some());
        }
        CURRENT_REPLAY
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&replay);
        let game = GameSession::start(
            game,
            first,
            replay,
            latest_replay.clone(),
            ledger,
            finished,
            Box::new(move |session| {
                if let Some(current) = Weak::upgrade(&forget) {
                    current
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .forget(session);
                }
                if let Some(stopped) = stopped {
                    stopped(session);
                }
            }),
            self.inline,
            move |view| {
                let update = GameUpdate { session, view };
                {
                    let mut latest = latest.lock().unwrap_or_else(PoisonError::into_inner);
                    // A replaced game's thread may emit once more as the next one starts.
                    if latest.as_ref().is_none_or(|l| l.session <= session) {
                        *latest = Some(update.clone());
                    }
                }
                emit(update);
            },
        );
        current.game = Some((session, game));
        current.replay = latest_replay;
        current.moves = Some(moves);
        Ok(session)
    }

    /// The latest view of the game in progress, or of the one that ended last: what a UI that
    /// lost its views (a page reload) shows to take up the game where it is. None before the
    /// game's first view, or with no game.
    pub fn current(&self) -> Option<GameUpdate> {
        let current = self.lock();
        let (session, _) = current.game.as_ref()?;
        self.latest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|u| u.session == *session)
    }

    /// The replay of the game in progress, or of the one that ended last, as of its latest
    /// decision: none for a prepared game, or before a game starts.
    pub fn current_replay(&self) -> Option<ReplayFile> {
        let replay = self.lock().replay.clone()?;
        replay
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The agent's latest decisions in the game in progress, or the one that ended last,
    /// oldest first, each with its search.
    pub fn agent_moves(&self) -> Vec<AgentMove> {
        self.lock()
            .moves
            .as_ref()
            .map(ai::latest)
            .unwrap_or_default()
    }

    /// Ends the game in progress and every game whose thread still runs, and waits for their
    /// threads to end: what a client does as it closes. Each game stops at once, and a search
    /// in progress ends within one of its iterations (`vellum_search::stop`). A game the human
    /// conceded still takes the concession and saves its result before its thread ends.
    /// Commands for the game in progress are refused afterwards.
    pub fn close(&self) {
        let retired = {
            let mut current = self.lock();
            let session = current.game.as_ref().map(|(session, _)| *session);
            current.retire();
            current.forgotten = session.or(current.forgotten);
            std::mem::take(&mut current.retired)
        };
        // Joined without the lock, which a game thread that panics takes to forget its game.
        for thread in retired {
            thread.join();
        }
        journal::info("session", "sessions closed", json!(null));
    }

    /// The human concedes game `session` ([`crate::Game::concede`]).
    pub fn concede(&self, session: SessionId) -> Result<(), SessionError> {
        self.with(
            "concede",
            json!({ "session": session.0 }),
            session,
            GameSession::concede,
        )
    }

    /// Answers the human's open decision `decision` with its candidate `index`.
    pub fn choose(&self, decision: DecisionId, index: CandidateIndex) -> Result<(), SessionError> {
        self.choose_request(ChooseRequest {
            decision,
            index,
            continuation: None,
        })
    }

    /// Answers the decision, optionally as part of the player's preceding choice.
    pub fn choose_request(&self, request: ChooseRequest) -> Result<(), SessionError> {
        let ChooseRequest {
            decision,
            index,
            continuation,
        } = request;
        let data = json!({ "decision": decision.seq, "index": index.0, "continuation": continuation.unwrap_or(false) });
        self.with("choose", data, decision.session, |game| {
            game.choose(request)
        })
    }

    /// Takes a click on the prompt of the human's open decision ([`crate::Game::click`]). The
    /// prompt's new state is the reply, and the latest view keeps it, so a UI that takes the
    /// game up again ([`Sessions::current`]) finds the prompt as the clicks left it.
    pub fn click(&self, request: ClickRequest) -> Result<ClickReply, SessionError> {
        let data = json!({ "decision": request.decision.seq, "revision": request.revision });
        let reply = self.with("click", data, request.decision.session, |game| {
            game.click(request)
        })?;
        let mut latest = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        if let (ClickReply::Open { prompt }, Some(update)) = (&reply, latest.as_mut())
            && let Status::Deciding { decision } = &mut update.view.status
            && decision.id == request.decision
            && decision.prompt.purpose == prompt.purpose
        {
            decision.prompt.clone_from(prompt);
        }
        Ok(reply)
    }

    /// Takes back the cast the human's open decision `decision` is part of.
    pub fn cancel(&self, decision: DecisionId) -> Result<(), SessionError> {
        let data = json!({ "decision": decision.seq });
        self.with("cancel", data, decision.session, |game| {
            game.cancel(decision)
        })
    }

    /// Takes back the human's latest answer from their open decision `decision`.
    pub fn undo(&self, decision: DecisionId) -> Result<(), SessionError> {
        let data = json!({ "decision": decision.seq });
        self.with("undo", data, decision.session, |game| game.undo(decision))
    }

    /// Passes on from the human's open decision `decision` to their next stop.
    pub fn pass_on(&self, decision: DecisionId) -> Result<(), SessionError> {
        let data = json!({ "decision": decision.seq });
        self.with("pass_on", data, decision.session, |game| {
            game.pass_on(decision)
        })
    }

    /// Has the AI answer the human's open decision `decision` for them: the agent the session
    /// plays its AI seats with, at the session's budget, answering from the human's seat with
    /// only what they can see ([`crate::Game::delegate`]). The answer is the human's own, which
    /// they can undo and the replay records as theirs. A decision that is not the human's open
    /// one is refused, as a [`Sessions::choose`] of it would be.
    pub fn delegate(&self, decision: DecisionId) -> Result<(), SessionError> {
        let data = json!({ "decision": decision.seq });
        let budget = self.budget;
        self.with("delegate", data, decision.session, |game| {
            game.delegate(decision, budget)
        })
    }

    /// Switches the human's priority stops in game `session`.
    pub fn set_stops(&self, session: SessionId, stops: StopsSetting) -> Result<(), SessionError> {
        let data = json!({ "stops": stops });
        self.with("set_stops", data, session, |game| game.set_stops(stops))
    }

    /// Runs the human's `command` on game `session`, journaling it with `data` and how it
    /// went: a refused command is how a UI out of step with the game shows itself, though
    /// most are a double click, so they go to the journal without a warning.
    fn with<R>(
        &self,
        command: &str,
        mut data: serde_json::Value,
        session: SessionId,
        f: impl FnOnce(&GameSession) -> Result<R, SessionError>,
    ) -> Result<R, SessionError> {
        let result = match &*self.lock() {
            Current {
                game: Some((current, game)),
                ..
            } if *current == session => f(game),
            Current {
                forgotten: Some(forgotten),
                ..
            } if *forgotten == session => Err(SessionError::Ended),
            _ => Err(SessionError::StaleSession { session }),
        };
        data["session"] = json!(session.0);
        match &result {
            Ok(_) => journal::debug("command", command, data),
            Err(e) => {
                data["error"] = json!(e);
                journal::info("command", format!("{command} refused: {e}"), data);
            }
        }
        result
    }

    fn lock(&self) -> MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where a game's replay goes: the replay directory, by start time and seed.
    /// A concession can finish after the next game starts, even with the same seed.
    fn replay_path(&self, seed: u64) -> Option<PathBuf> {
        static LAST: Mutex<std::time::Duration> = Mutex::new(std::time::Duration::ZERO);
        let dir = self.replays.as_ref()?;
        let time = {
            let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
            // The system clock can repeat a timestamp or move backward while the previous
            // game's writer still has a save pending.
            let time = now().max(*last + std::time::Duration::from_nanos(1));
            *last = time;
            time
        };
        Some(dir.join(format!(
            "{}.{:09}-{seed}.json",
            time.as_secs(),
            time.subsec_nanos()
        )))
    }
}

/// The commit of this build, as replay files record it: `-dirty` marks a checkout with
/// uncommitted changes.
fn build_commit() -> &'static str {
    static COMMIT: OnceLock<String> = OnceLock::new();
    COMMIT.get_or_init(|| match bugs::commit() {
        (commit, true) => format!("{commit}-dirty"),
        (commit, false) => commit,
    })
}

fn clock_seed() -> u64 {
    // The low 64 bits of the nanoseconds: any seed will do.
    #[allow(clippy::cast_possible_truncation)]
    let seed = now().as_nanos() as u64;
    seed
}

fn now() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}
