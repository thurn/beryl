//! The session thread (docs/vellum-3d.md, "Threads"). The frame thread never calls a function of
//! `Sessions`, because one can wait on a lock: it sends each `SessionCommand` down a channel,
//! and this thread calls the function the command names and hands the result back to the host
//! as an `Input::Reply`, which wakes the event loop. A bug report goes down the same channel,
//! so that it is written after every command sent before it, and its result comes back as an
//! `Input::BugSaved`.
//!
//! When a game starts or resumes, the thread gives the client the card store's records for both
//! decklists, both sideboards and the tokens their cards make (`Input::Cards`), from which the
//! client lists the match's faces for the host's asset workers to prepare (docs/vellum-3d.md,
//! "Preparation"). A manual table gives the records of each deck loaded at it and of each card
//! its views show (`crate::cards`).
//!
//! The thread puts itself in the default scheduling class before it starts or resumes a game.
//! The game's thread and the search threads are started from it and inherit that class, so the
//! AI runs below drawing and the asset workers (decision C9) with no hook in the session or the
//! search, and as fast as the web app's session, which runs in the same class.
//! `--search-class` puts it in another class, to compare them.
//!
//! If `Session::begin`, `Session::run` or `Session::save_bug` panics, the session thread catches
//! the panic, writes it to the journal, sends `Input::Failure(Failure::GameStopped)` to the
//! client, drops the broken session and rebuilds it on the same thread without calling `begin`.
//! A session rebuilt this way starts with no game; the notice's Resume button then asks it to
//! resume the newest unfinished game from its save.

mod calibration;
mod guard;
#[cfg(not(feature = "tools"))]
mod no_playground;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use vellum_protocol::prompt::MsgText;

use app_client::command::{Reply, SessionCommand};
use app_client::{Failure, Input};
use game_manual::manual::tokens;
use vellum_host::{Class, Handle, Inbox, spawn_named};
use vellum_protocol::AgentView;
use vellum_protocol::ipc::{
    LobbyChange, Platform, TableHostRequest, TableHostSettings, TableJoinRequest,
    TableLobbyRequest, TableResumeRequest,
};
use vellum_session::ai::AgentMove;
use vellum_session::bugs::PlaygroundExample;
use vellum_session::card_records::{
    CardRecords, CardRecordsRequest, card_records, token_record_key,
};
use vellum_session::{GameUpdate, Prepared, SessionId, Sessions, StartGame};
use vellum_shell::Dirs;
use vellum_table_session::TableEvent;
use vellum_table_session::connections::TableConnections;
use vellum_table_session::decks::{self, Decks};

use crate::bugs::Job;
use crate::cards::CardFeed;
#[cfg(feature = "tools")]
use crate::playground;
#[cfg(not(feature = "tools"))]
use no_playground as playground;

/// What answers the frame thread's commands: `Sessions`, or a test's stand-in.
pub trait Session {
    /// Called once on the session thread before the first command: starts or resumes a game.
    fn begin(&mut self) {}

    /// The start screen was drawn and the host's startup asset work finished.
    fn start_screen_ready(&mut self) {}

    /// Calls the function of the session that `command` names, and returns its result.
    fn run(&mut self, command: SessionCommand) -> Reply;

    /// Writes a bug report, with what the session knows of the game.
    ///
    /// # Errors
    ///
    /// When the report cannot be written, with the reason the client shows.
    fn save_bug(&mut self, job: Job) -> Result<(), String> {
        job.write(None, None)
    }

    /// Called once on the session thread after the last command, when the frame thread has
    /// closed its end.
    fn end(&mut self) {}
}

/// The frame thread's end of the session thread: where commands go. Dropping it ends the
/// session thread once it has run every command sent so far, and waits briefly for it.
pub struct Commands {
    sender: Option<Sender<Work>>,
    thread: Option<Handle<()>>,
    startup_sent: bool,
}

impl Commands {
    /// Sends `command` to the session thread and returns at once.
    pub fn send(&self, command: SessionCommand) {
        // The thread ends only when this handle is dropped, so a failed send means it
        // panicked, and the panic has already been printed.
        if let Some(sender) = &self.sender {
            let _ = sender.send(Work::Command(command));
        }
    }

    /// Tells the session once that the start screen is ready.
    pub fn start_screen_ready(&mut self) {
        if !std::mem::replace(&mut self.startup_sent, true)
            && let Some(sender) = &self.sender
        {
            let _ = sender.send(Work::StartScreenReady);
        }
    }

    /// Sends a bug report to be written on the session thread and returns at once.
    pub fn save_bug(&self, job: Job) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Work::Bug(Box::new(job)));
        }
    }

    /// Ends the session thread once it has run every command sent so far, and waits briefly.
    pub fn close(self) {
        drop(self);
    }

    /// Closes the command channel and waits at most `wait` for the session thread.
    pub fn close_within(mut self, wait: Duration) {
        self.finish_within(wait);
    }

    /// Closes the command channel and joins the session before the host replaces the client.
    pub(crate) fn close_and_join(mut self) {
        drop(self.sender.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn finish_within(&mut self, wait: Duration) {
        drop(self.sender.take());
        let Some(thread) = self.thread.take() else {
            return;
        };
        let start = Instant::now();
        while !thread.is_finished() {
            let remaining = wait.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                vellum_session::journal::warn(
                    "session",
                    "session thread did not finish while closing",
                    serde_json::json!({ "wait_ms": wait.as_millis() }),
                );
                return;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(10)));
        }
        let _ = thread.join();
    }
}

const CLOSE_WAIT: Duration = Duration::from_secs(2);

impl Drop for Commands {
    fn drop(&mut self) {
        self.finish_within(CLOSE_WAIT);
    }
}

/// The name of the session thread.
pub const THREAD: &str = "session";

/// Starts the session thread in `class`: `make` builds the session there, which `begin`s,
/// runs each command sent, sending each reply to `inbox`, and `end`s when `Commands` is
/// dropped. If `begin`, `run` or `save_bug` panics, the thread journals the panic, tells the
/// client `Failure::GameStopped`, drops the broken session and calls `make` again without
/// calling `begin`.
///
/// # Panics
///
/// When the system cannot start a thread.
pub fn spawn<S: Session>(
    class: Class,
    make: impl FnMut() -> S + Send + 'static,
    inbox: Inbox,
) -> Commands {
    let (sender, commands) = channel::<Work>();
    let thread = spawn_named(THREAD, move || {
        vellum_host::set_class(class);
        guard::run(make, commands, &inbox);
    });
    Commands {
        sender: Some(sender),
        thread: Some(thread),
        startup_sent: false,
    }
}

/// What the session thread is sent.
enum Work {
    Command(SessionCommand),
    StartScreenReady,
    Bug(Box<Job>),
}

/// The real session. Its views go to the host's inbox as they are emitted.
pub struct Live {
    sessions: Sessions,
    /// The manual table, which numbers its sessions in the same sequence as `sessions` and
    /// sends its views to the same inbox, as the web app's `table_*` commands share one.
    tables: TableConnections,
    /// The deck library, in the folder the web app keeps its decks in (`decks` in the data
    /// folder), so that a deck saved in one app is offered in the other.
    decks: Decks,
    /// The host's inbox, which `begin` sends the agents to.
    inbox: Inbox,
    /// The pending or running startup search, when this launch can calibrate.
    calibration: Option<calibration::Startup>,
    /// The game `begin` starts in place of resuming one (`--agent`), and the agent that answers
    /// for the viewer in it, if any.
    played_by: Option<(StartGame, Option<String>)>,
    /// The replay file `--replay` asked to resume in place of the newest game.
    resume: Option<PathBuf>,
    /// The solo manual table save `--table` asked to reopen in place of the newest game.
    resume_table: Option<PathBuf>,
    /// The agents `--offer` puts before the session's own on the start screen, whose games are
    /// played against the first agent offered.
    offered: Vec<AgentView>,
    /// The card records last given to the client, which the manual table's views add to.
    cards: CardFeed,
    /// Whether the game in progress is a card's playground example, whose views give the
    /// client the records of the cards they show, as the manual table's do: a prepared game
    /// has no decklist to give them from.
    by_view: Arc<AtomicBool>,
    /// The playground example played now and the session it was started in, which a bug
    /// report saved during its game names.
    playground: Option<(SessionId, PlaygroundExample)>,
}

impl Live {
    /// Sessions that keep their replays and ledger in the data folder of `dirs`, the web app's,
    /// or keep none without it, and send every view to `inbox`. The manual table keeps its
    /// saves, settings and deck library in the same folder, or in the system's temporary folder
    /// without it.
    #[must_use]
    pub fn new(dirs: Option<Dirs>, inbox: Inbox) -> Self {
        Self::showing(dirs, inbox, Some)
    }

    /// As `new`, with each view of a game passed through `shown` before it is sent, which
    /// gives the view to send or None to send nothing.
    pub(crate) fn showing(
        dirs: Option<Dirs>,
        inbox: Inbox,
        shown: impl Fn(GameUpdate) -> Option<GameUpdate> + Send + Sync + 'static,
    ) -> Self {
        let calibration = dirs.is_some().then(calibration::Startup::default);
        let views = inbox.clone();
        let cards = CardFeed::new(inbox.clone());
        let by_view = Arc::new(AtomicBool::new(false));
        let (view_cards, named) = (cards.clone(), Arc::clone(&by_view));
        let emit = move |update: GameUpdate| {
            let Some(update) = shown(update) else {
                return;
            };
            if named.load(Ordering::Relaxed) {
                view_cards.view(&update.view);
            }
            views.send(Input::Update(Box::new(update)));
        };
        let data = dirs.as_ref().map_or_else(
            || std::env::temp_dir().join("vellum-client-tables"),
            |dirs| dirs.data.clone(),
        );
        let decks = Decks::new(data.join("decks"));
        let (stops, moves, started) = (inbox.clone(), inbox.clone(), inbox.clone());
        let sessions = match dirs {
            Some(dirs) => vellum_shell::sessions(&vellum_cards::CARDS, &dirs, emit),
            None => Sessions::new(&vellum_cards::CARDS, None, emit),
        }
        // A game whose thread panicked is forgotten, and the client hears of it.
        .with_stopped(move |session| {
            stops.send(Input::GameStopped(session));
        })
        // The app measures the AI's decision times per game (`field::Measures`).
        .with_moves(move |session, m| {
            moves.send(Input::AiMove {
                session,
                think_ms: m.ms,
                wall_ms: m.wall_ms,
            });
        })
        // Telemetry uses the replay's file stem as the game id and skips `match_started` for
        // resumed games.
        .with_started(move |session, replay, resumed| {
            let game = replay
                .and_then(|path| path.file_stem())
                .and_then(|stem| stem.to_str())
                .map(str::to_owned);
            started.send(Input::GameStarted {
                session,
                game,
                resumed,
            });
        });
        let table_views = inbox.clone();
        let table_cards = cards.clone();
        let events = inbox.clone();
        // The table's link state is not sent on its own: each of the table's views carries it,
        // and the client reads it there (`manual::link`).
        let tables = TableConnections::new(
            sessions.session_ids(),
            data,
            move |update: vellum_protocol::GameUpdate| {
                // The records first, so that the view's cards show their faces once prepared.
                table_cards.view(&update.view);
                table_views.send(Input::Update(Box::new(update)));
            },
            move |event| match event {
                TableEvent::Lobby(update) => {
                    events.send(Input::Lobby(Box::new(update)));
                }
                TableEvent::Error(reason) => {
                    events.send(Input::TableError(reason));
                }
                TableEvent::VersionMismatch(reason) => {
                    events.send(Input::VersionMismatch(reason));
                }
                TableEvent::Link(_) => {}
            },
        );
        Self {
            sessions,
            tables,
            decks,
            inbox,
            calibration,
            played_by: None,
            resume: None,
            resume_table: None,
            offered: Vec::new(),
            cards,
            by_view,
            playground: None,
        }
    }

    /// The same sessions, which upload each finished game's replay through `replays` when the
    /// game is over and its replay is saved (`Sessions::with_finished`). The telemetry reads
    /// and gzips the file on the game's thread and spools it only while gameplay logs are on.
    #[must_use]
    pub fn uploading(self, replays: Option<vellum_telemetry::Replays>) -> Self {
        let Some(replays) = replays else {
            return self;
        };
        Self {
            sessions: self.sessions.with_finished(move |path| {
                replays.upload(path);
            }),
            ..self
        }
    }

    /// The same sessions, whose start screen offers the agents `names` before the session's
    /// own, so that its games are played against the first of them in place of the champion.
    /// A name no agent has is left out.
    #[must_use]
    pub fn offering(mut self, names: &[String]) -> Self {
        self.offered = (names.iter())
            .filter_map(|name| vellum_search::agent(name))
            .map(vellum_session::agent_view)
            .collect();
        self
    }

    /// The same sessions, which resume the game in the replay file at `path` on `begin` in place
    /// of the newest game, saving nothing (`Sessions::resume_replay`).
    #[must_use]
    pub fn resuming(mut self, path: PathBuf) -> Self {
        self.resume = Some(path);
        self
    }

    /// The same sessions, which reopen the local manual table in `path` on `begin`.
    #[must_use]
    pub fn resuming_table(mut self, path: PathBuf) -> Self {
        self.resume_table = Some(path);
        self
    }

    /// The same sessions, which start a fresh game of `deck` (a key in `vellum_protocol::DECKS`)
    /// between `opponent` and `agent`, which answers for the viewer, dealt from `seed`, instead
    /// of resuming one.
    ///
    /// # Errors
    ///
    /// When `deck` is not a known key, naming the valid keys.
    pub fn played_by(
        mut self,
        agent: &str,
        opponent: &str,
        deck: &str,
        seed: u64,
    ) -> Result<Self, String> {
        let start =
            vellum_session::start_game(deck, opponent, seed).map_err(|error| error.to_string())?;
        self.played_by = Some((start, Some(agent.to_owned())));
        Ok(self)
    }

    /// The same sessions, which start `start` on `begin` with the viewer answering their own
    /// decisions.
    #[must_use]
    pub(crate) fn playing(mut self, start: StartGame) -> Self {
        self.played_by = Some((start, None));
        self
    }

    /// The same sessions, playing each game on the thread that sends the session its commands
    /// (`Sessions::on_calling_thread`) with every agent searching at `budget`.
    #[must_use]
    pub(crate) fn on_calling_thread(self, budget: vellum_search::Budget) -> Self {
        Self {
            sessions: self.sessions.on_calling_thread().with_budget(budget),
            ..self
        }
    }

    /// Where the game in progress stands, when it plays on the calling thread.
    pub(crate) fn progress(&self) -> Option<vellum_session::Progress> {
        self.sessions.progress()
    }

    /// The same sessions, which start a fresh game of `deck` (default `options::DECK`) against
    /// `opponent` (default `options::OPPONENT`), with the agent `name` answering the person's
    /// decisions in their place: for a phone's unattended runs, which measure drawing while
    /// the AI searches. The seed is `seed`, or the clock's when `None`, as `Sessions::start`
    /// deals one.
    ///
    /// # Errors
    ///
    /// When `deck` is not a known key, naming the valid keys.
    pub fn with_stand_in(
        self,
        name: &str,
        deck: Option<&str>,
        opponent: Option<&str>,
        seed: Option<u64>,
    ) -> Result<Self, String> {
        let seed = seed.unwrap_or_else(clock_seed);
        self.played_by(
            name,
            opponent.unwrap_or(crate::options::OPPONENT),
            deck.unwrap_or(crate::options::DECK),
            seed,
        )
    }
}

/// A seed from the system clock, as `Sessions::start` deals one.
#[must_use]
pub(crate) fn clock_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64)
}

impl Live {
    /// Gives the client the card records of the game in progress when its decklists differ
    /// from those it was last given records for. The game's first views may reach the client
    /// before the records do; its cards then show their faces once the host has prepared them.
    fn give_cards(&mut self) {
        self.by_view.store(false, Ordering::Relaxed);
        self.playground = None;
        let Some(replay) = self.sessions.current_replay() else {
            return;
        };
        // A sideboard card can enter the game (a wish's pick, a companion), so it needs a
        // record as a main deck card does.
        let printings = vellum_session::printings::printings_of(&replay.decks);
        let lists: Vec<_> = replay.decks.into_iter().chain(replay.sideboards).collect();
        let records = || {
            let mut records = decklist_records(&lists);
            vellum_session::card_records::add_printings(&mut records, printings);
            records
        };
        self.cards.decks(lists.clone(), records);
    }

    /// Starts the card's playground variant in place of the game in progress (`start_prepared`).
    fn start_playground(&mut self, card: String, variant: String) -> Result<SessionId, String> {
        let session = self.start_prepared(playground::prepared(&card, &variant)?)?;
        self.playground = Some((session, PlaygroundExample { card, variant }));
        Ok(session)
    }

    /// Starts `prepared` in place of the game in progress, its views giving the client the
    /// records of the cards they show: a prepared game has no decklist to give them from.
    pub(crate) fn start_prepared(&mut self, prepared: Prepared) -> Result<SessionId, String> {
        self.by_view.store(true, Ordering::Relaxed);
        (self.sessions.start_prepared(prepared)).map_err(|error| error.to_string())
    }

    /// Gives the client the records of a deck loaded at the manual table, before the table's
    /// views show its cards.
    fn give_deck(&self, main: &[(String, u16)], side: &[(String, u16)]) {
        (self.cards).names(main.iter().chain(side).map(|(name, _)| name.as_str()));
    }
}

/// The card store's records for every card of `decks`, main decks and sideboards alike, and
/// every token or emblem those cards make.
#[must_use]
pub fn decklist_records(decks: &[Vec<(u8, String)>]) -> CardRecords {
    let mut names = BTreeSet::new();
    let tokens_of = |name: &str, names: &mut BTreeSet<String>| {
        let Some(card) = vellum_cards::CARDS.get(name) else {
            return;
        };
        for &token in card.tokens {
            if let Some(key) = token_record_key(&vellum_cards::CARDS, token) {
                names.insert(key.into_string());
            } else {
                names.extend(
                    token
                        .face_ixs()
                        .map(|face| token.face_name(face).to_owned()),
                );
            }
        }
    };
    for (_, name) in decks.iter().flatten() {
        names.insert(name.clone());
        tokens_of(name, &mut names);
    }
    // A dungeon is never in a decklist: a card ventures into it from outside the game, and its
    // rooms make tokens (Lost Mine of Phandelver's Goblin) that no deck card lists. Without
    // their records those tokens draw as a card back.
    for &card in vellum_cards::CARDS.cards() {
        let name = card.name;
        let is_dungeon = vellum_card_store::STORE.card(name).is_some_and(|record| {
            (record.faces.first()).is_some_and(|face| face.type_line.split_whitespace().next() == Some("Dungeon"))
        });
        if is_dungeon {
            tokens_of(name, &mut names);
        }
    }
    card_records(
        &CardRecordsRequest {
            names: names.into_iter().collect(),
        },
        &vellum_cards::CARDS,
    )
}

/// One search of the opponent's: how long its decision took in milliseconds, search and all,
/// as the game timed it, and the rollouts and engine steps it spent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Searched {
    pub ms: u64,
    pub rollouts: u64,
    pub work: u64,
}

impl Searched {
    /// The search behind `decision`, or `None` when it made its answer without one.
    #[must_use]
    pub fn of(decision: &AgentMove) -> Option<Self> {
        let search = decision.search.as_ref()?;
        Some(Self {
            ms: decision.ms,
            rollouts: u64::from(search.rollouts),
            work: search.work,
        })
    }
}

/// What `searches` did, one line: how many there were, the rollouts and engine steps they
/// spent, and both a second of thinking. `None` when they took no time.
#[must_use]
pub fn search_report(searches: &[Searched]) -> Option<String> {
    let ms: u64 = searches.iter().map(|s| s.ms).sum();
    if ms == 0 {
        return None;
    }
    let rollouts: u64 = searches.iter().map(|s| s.rollouts).sum();
    let work: u64 = searches.iter().map(|s| s.work).sum();
    let seconds = ms as f64 / 1e3;
    Some(format!(
        "vellum: search: {} decisions searched in {seconds:.1} s, {rollouts} rollouts and \
         {work} engine steps: {:.0} rollouts/s, {:.0} engine steps/s",
        searches.len(),
        rollouts as f64 / seconds,
        work as f64 / seconds,
    ))
}

impl Session for Live {
    /// Starts the game `played_by` asked for, or resumes the replay file `resuming` named, or
    /// otherwise resumes the newest unfinished game, as the web app does on launch. Then it
    /// sends the saved tables and the agents a person may play, which put the client on the
    /// start screen when no game has sent a view.
    fn begin(&mut self) {
        let mut moved_aside = false;
        let mut resumed = false;
        if let Some((start, agent)) = &self.played_by {
            if let Err(error) = self.sessions.start_game(start, agent.as_deref()) {
                eprintln!("vellum: the game did not start: {error:?}");
            }
        } else if let Some(path) = &self.resume {
            if let Err(error) = self.sessions.resume_replay(path) {
                eprintln!("vellum: {} does not resume: {error}", path.display());
            }
        } else if let Some(path) = &self.resume_table {
            if let Err(error) = self.tables.resume_local_file(path) {
                eprintln!(
                    "vellum: {} does not reopen: {}",
                    path.display(),
                    MsgText(&error.reason)
                );
            } else if let Some(report) = self.tables.current_report() {
                for deck in &report.decks {
                    self.give_deck(&deck.main, &deck.side);
                }
            }
        } else {
            let restored = vellum_shell::resume_latest(&self.sessions);
            moved_aside = restored.moved_aside > 0;
            resumed = restored.session.is_some();
        }
        self.give_cards();
        // Before the agents, which open the start screen, so that its first frame lists the
        // saved tables rather than moving everything once they arrive.
        let saved = self.tables.saved(Platform::current());
        (self.inbox).send(Input::Reply(Reply::TableSaved(
            saved.map_err(|error| error.reason),
        )));
        let mut agents = self.offered.clone();
        agents.extend(vellum_session::agents());
        self.inbox.send(Input::Agents(agents));
        if moved_aside {
            self.inbox.send(Input::Failure(Failure::SaveNotRestored));
        }
        if resumed
            || self.played_by.is_some()
            || self.resume.is_some()
            || self.resume_table.is_some()
        {
            self.calibration = None;
        }
    }

    fn start_screen_ready(&mut self) {
        if let Some(calibration) = &mut self.calibration {
            calibration.start(&self.inbox);
        }
    }

    fn run(&mut self, command: SessionCommand) -> Reply {
        self.cancel_calibration_for(&command);
        let sessions = &self.sessions;
        match command {
            SessionCommand::Click(request) => Reply::Click(sessions.click(request)),
            SessionCommand::Start(request) => {
                let started = sessions.start(&request).map(|_| ());
                self.give_cards();
                Reply::Started(started)
            }
            SessionCommand::Resume => {
                let moved_aside = vellum_shell::resume_latest(sessions).moved_aside > 0;
                self.give_cards();
                if moved_aside {
                    self.inbox.send(Input::Failure(Failure::SaveNotRestored));
                }
                Reply::Done(Ok(()))
            }
            SessionCommand::Choose(request) => Reply::DecisionAction {
                decision: request.decision,
                result: sessions.choose_request(request),
            },
            SessionCommand::Cancel(decision) => Reply::DecisionAction {
                decision,
                result: sessions.cancel(decision),
            },
            SessionCommand::Undo(decision) => Reply::DecisionAction {
                decision,
                result: sessions.undo(decision),
            },
            SessionCommand::PassOn(decision) => Reply::Done(sessions.pass_on(decision)),
            SessionCommand::SetStops(session, stops) => {
                Reply::Done(sessions.set_stops(session, stops))
            }
            SessionCommand::Concede(session) => Reply::Done(sessions.concede(session)),
            SessionCommand::TableSolo(request) => {
                self.give_deck(&request.deck.main, &request.deck.side);
                Reply::TableSolo(self.tables.solo(request))
            }
            SessionCommand::TableAct(action) => Reply::TableAct(self.tables.act(action)),
            SessionCommand::TableAnswer(answer) => Reply::TableAct(self.tables.answer(answer)),
            SessionCommand::TableLeave => {
                Reply::TableLeave(self.tables.leave().map_err(|error| error.reason))
            }
            SessionCommand::TableHost { name, link } => {
                let request = TableHostRequest {
                    link,
                    settings: TableHostSettings {
                        name,
                        starting_life: None,
                        starting_hand_size: None,
                    },
                };
                let hosted = self.tables.host(Platform::current(), request);
                Reply::TableOpen(hosted.map(|_| ()).map_err(|error| error.reason))
            }
            SessionCommand::TableJoin { invite, name } => {
                let joined = self.tables.join(TableJoinRequest { invite, name });
                Reply::TableOpen(joined.map(|_| ()).map_err(|error| error.reason))
            }
            SessionCommand::TableResume(id) => {
                let resumed = self
                    .tables
                    .resume(Platform::current(), &TableResumeRequest { id });
                Reply::TableOpen(resumed.map(|_| ()).map_err(|error| error.reason))
            }
            SessionCommand::TableSaved => Reply::TableSaved(
                (self.tables.saved(Platform::current())).map_err(|error| error.reason),
            ),
            SessionCommand::TableLobby(change) => {
                match &change {
                    LobbyChange::LoadDeck { main, side } => self.give_deck(main, side),
                    LobbyChange::Sideboard {
                        into_main,
                        into_side,
                    } => self.give_deck(into_main, into_side),
                    _ => {}
                }
                let lobby = self.tables.lobby(TableLobbyRequest { change });
                Reply::TableLobby(lobby.map(|lobby| lobby.map(Box::new)))
            }
            SessionCommand::CardSearch(text) => {
                let hits = vellum_table_session::decks::search(&tokens::request(text.clone()));
                Reply::CardSearch(text, hits)
            }
            SessionCommand::DeckList => Reply::DeckList(decks::list(&self.decks)),
            SessionCommand::DeckImport(request) => {
                Reply::DeckImport(decks::import(&self.decks, request))
            }
            SessionCommand::PlaygroundFind(text) => {
                Reply::PlaygroundFound(text.clone(), playground::find(&text))
            }
            SessionCommand::PlaygroundExamples(card) => {
                Reply::PlaygroundExamples(playground::examples(&card))
            }
            SessionCommand::PlaygroundStart { card, variant } => {
                Reply::PlaygroundStarted(self.start_playground(card, variant))
            }
        }
    }

    fn save_bug(&mut self, job: Job) -> Result<(), String> {
        let latest = job.latest_session();
        let job = match &self.playground {
            Some((session, example)) if latest == Some(*session) => {
                job.in_playground(example.clone())
            }
            _ => job,
        };
        let manual = self.tables.current_report().filter(|report| {
            latest.is_none()
                || report
                    .update
                    .as_ref()
                    .is_some_and(|u| Some(u.session) == latest)
        });
        job.write(Some(&self.sessions), manual)
    }

    /// Shuts the manual table down so that it can be resumed, as the web app does on quit.
    /// With `--agent`, prints what the opponent's searches did (`search_report`), over the
    /// latest of its decisions the session keeps (200).
    /// Closes the manual table, stops every game and waits for its thread, and waits for the
    /// bug reports being filed: the session thread ends only once no game or report it started
    /// still runs. A conceded game still saves its result first.
    fn end(&mut self) {
        self.calibration = None;
        self.tables.shutdown();
        self.sessions.close();
        // Only locally built desktop apps with `developer-filing` have a local filing queue.
        #[cfg(all(
            feature = "developer-filing",
            not(any(target_os = "ios", target_os = "android"))
        ))]
        vellum_session::bugs::filing::wait();
        if !matches!(self.played_by, Some((_, Some(_)))) {
            return;
        }
        let searches: Vec<Searched> = self
            .sessions
            .agent_moves()
            .iter()
            .filter_map(Searched::of)
            .collect();
        let report = search_report(&searches);
        println!(
            "{}",
            report.unwrap_or_else(|| "vellum: search: nothing was searched".to_owned())
        );
    }
}

#[cfg(test)]
mod tests;
