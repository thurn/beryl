//! Runs the manual table and publishes each accepted action's view on the game feed.

use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::Receiver};

use serde_json::Value;
use vellum_link::guest::{self, Event, Guest};
use vellum_link::host::Sender;
use vellum_link::wire::Hello;
use vellum_link::{Link, LinkError, PING_INTERVAL};
use vellum_messages::Msg;
use vellum_protocol::ipc::{
    LobbyUpdate, SavedTable, TABLE_LINK, TABLE_LOBBY, TableAnswerRequest, TableLobbyRequest,
    TableRequest,
};
use vellum_protocol::protocol::{Answer, LinkState, TableAction};
use vellum_protocol::{GameUpdate, SessionId, SessionIds, WIRE_HASH};
use vellum_table::action::Flow;
use vellum_table::deck::Deck;
use vellum_table::save::SaveError;
use vellum_table::{Action, Chance, Log, Refusal, Seat, Table};

use crate::guest::GuestSession;
use crate::prompt::PromptState;
use crate::publication::PublishedTable;
use crate::saves::{self, HostSettings, Save};
use crate::{ai, host::HostSession};

#[path = "local.rs"]
mod local;
use local::{Local, LocalMode, read_local_header};

const LOCAL: Seat = Seat(0);

pub(super) type Emit = Arc<dyn Fn(GameUpdate) + Send + Sync>;
pub(super) type EmitEvent = Arc<dyn Fn(TableEvent) + Send + Sync>;

/// Events outside the game feed for a linked table.
#[derive(Debug, PartialEq)]
pub enum TableEvent {
    Link(LinkState),
    Error(Msg),
    /// The handshake refused the other player because their build speaks another version of
    /// the table protocol (`Hello.wire` differs from `WIRE_HASH`). The reason is
    /// `vellum_link::wire::VERSION_MISMATCH`. The app shows it as an error, and an app that can
    /// update itself first checks whether a newer version would let the two players join.
    VersionMismatch(String),
    Lobby(LobbyUpdate),
}

impl TableEvent {
    /// The same event name and payload on both app transports.
    pub fn into_message(self) -> (&'static str, Value) {
        match self {
            Self::Link(state) => (TABLE_LINK, serde_json::json!(state)),
            Self::Error(reason) => (
                TABLE_LINK,
                serde_json::json!({ "kind": "error", "reason": reason }),
            ),
            Self::VersionMismatch(reason) => Self::Error(Msg::literal(reason)).into_message(),
            Self::Lobby(lobby) => (TABLE_LOBBY, serde_json::json!(lobby)),
        }
    }
}

pub struct TableSessions {
    ids: SessionIds,
    // Serialize replacements with solo actions and stop the old table before publishing the next.
    current: Mutex<Option<Current>>,
    emit: Emit,
    emit_event: EmitEvent,
    directory: Option<PathBuf>,
}

enum Current {
    Local(Box<Local>),
    Hosted(HostSession),
    Joined(GuestSession),
}

enum Departure {
    Host(Sender),
    Guest(Guest),
}

struct Stopped {
    departure: Option<Departure>,
    session: Option<Current>,
}

impl Current {
    fn stop(&self) -> Option<Departure> {
        match self {
            Self::Local(_) => None,
            Self::Hosted(host) => host.stop().map(Departure::Host),
            Self::Joined(guest) => guest.stop().map(Departure::Guest),
        }
    }
}

/// One seat's deck at a manual table, for bug reports and card preparation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDeckSnapshot {
    pub seat: u8,
    pub name: Option<String>,
    pub main: Vec<(String, u16)>,
    pub side: Vec<(String, u16)>,
}

/// What a bug report needs from the active manual table.
#[derive(Clone, Debug, PartialEq)]
pub struct TableReportSnapshot {
    pub kind: &'static str,
    pub update: Option<GameUpdate>,
    pub decks: Vec<TableDeckSnapshot>,
    pub save: Option<Vec<u8>>,
    pub reopenable: bool,
}

impl TableSessions {
    /// Use the engine's `SessionIds` if both sessions send to the same stage.
    /// The emitter sends updates in order and must not call back into this session.
    pub fn new(ids: SessionIds, emit: impl Fn(GameUpdate) + Send + Sync + 'static) -> Self {
        Self {
            ids,
            current: Mutex::default(),
            emit: Arc::new(emit),
            emit_event: Arc::new(|_| {}),
            directory: None,
        }
    }

    /// Use a caller-supplied data directory for hosted saves.
    pub fn with_data_dir(
        ids: SessionIds,
        data_dir: impl Into<PathBuf>,
        emit: impl Fn(GameUpdate) + Send + Sync + 'static,
    ) -> Self {
        Self {
            directory: Some(data_dir.into().join("tables")),
            ..Self::new(ids, emit)
        }
    }

    /// Set the emitter for link and lobby notifications. Like the game
    /// emitter, it must not call back into the session.
    #[must_use]
    pub fn with_events(mut self, emit: impl Fn(TableEvent) + Send + Sync + 'static) -> Self {
        self.emit_event = Arc::new(emit);
        self
    }

    /// Start a table with one seat, replacing any table after its new view is ready.
    pub fn solo(&self, deck: Deck) -> Result<SessionId, Refusal> {
        self.solo_seeded(deck, RandomState::new().hash_one(0_u8))
    }

    /// Start a solo table with a repeatable shuffle for a recorded run.
    pub fn solo_seeded(&self, deck: Deck, seed: u64) -> Result<SessionId, Refusal> {
        self.open_local(Some(deck), seed, LocalMode::Solo)
    }

    pub(super) fn solo_lobby(&self) -> Result<SessionId, Refusal> {
        self.open_local(None, RandomState::new().hash_one(0_u8), LocalMode::Solo)
    }

    pub(super) fn ai_lobby(&self) -> Result<SessionId, Refusal> {
        self.ai_lobby_seeded(RandomState::new().hash_one(0_u8))
    }

    /// Start a two-seat AI lobby with repeatable opening rolls and shuffles.
    pub fn ai_lobby_seeded(&self, seed: u64) -> Result<SessionId, Refusal> {
        self.open_local(None, seed, LocalMode::Ai { deck_name: None })
    }

    /// Load the opponent's saved deck. It uses the same main deck in each game.
    pub fn load_ai_deck(&self, deck: Deck) -> Result<(), Refusal> {
        let mut current = self.lock();
        let Some(Current::Local(local)) = current.as_mut() else {
            return Err(Refusal::Permission);
        };
        let LocalMode::Ai { deck_name } = &mut local.mode else {
            return Err(Refusal::Permission);
        };
        if local.table.choosing_first() {
            return Err(Refusal::INVALID);
        }
        local.table.apply_host(
            ai::AI,
            &Action::LoadDeck {
                seat: ai::AI,
                main: deck.main,
                side: deck.side,
            },
        )?;
        *deck_name = Some(deck.name);
        (self.emit)(local.update());
        (self.emit_event)(TableEvent::Lobby(local.lobby()));
        Ok(())
    }

    fn open_local(
        &self,
        deck: Option<Deck>,
        seed: u64,
        mode: LocalMode,
    ) -> Result<SessionId, Refusal> {
        let mut current = self.lock();
        let deck_name = deck
            .as_ref()
            .map(|d| d.name.trim().to_owned())
            .filter(|n| !n.is_empty());
        let table = Table::new(mode.seats());
        let log = Log::new(&table);
        let mut table = PublishedTable::new(table, log, Chance::fresh(seed))?;
        if let Some(deck) = deck {
            table.apply_host(
                LOCAL,
                &Action::LoadDeck {
                    seat: LOCAL,
                    main: deck.main,
                    side: deck.side,
                },
            )?;
            table.apply_host(
                LOCAL,
                &Action::Start {
                    first: LOCAL,
                    opening: false,
                },
            )?;
        }
        if mode.is_ai() {
            table.set_names(vec![None, Some("AI".into())]);
        }
        let session = self.ids.allocate();
        let local = Local {
            table,
            session,
            seed,
            deck_name,
            mode,
            ai_error: None,
        };
        let update = local.update();
        let lobby = local.lobby();
        let previous = replace(&mut current, Current::Local(Box::new(local)));
        (self.emit)(update);
        (self.emit_event)(TableEvent::Lobby(lobby));
        drop(current);
        leave_link(previous);
        Ok(session)
    }

    /// Reopens a local manual table from its recorded actions, replacing the active table.
    pub fn resume_local_file(&self, path: &std::path::Path) -> Result<SessionId, SaveError> {
        let file = std::fs::File::open(path)?;
        let mut reader = io::BufReader::new(file);
        let (table, log, chance) = vellum_table::save::open_with_chance(&mut reader)?;
        let (seed, deck_name, mode) = read_local_header(path);
        if table.players.len() != usize::from(mode.seats()) {
            return Err(SaveError::InvalidEntry(0));
        }
        let published = PublishedTable::new(table, log, chance)
            .map_err(|refusal| SaveError::Replay { entry: 0, refusal })?;
        let mut current = self.lock();
        let session = self.ids.allocate();
        let mut local = Local {
            table: published,
            session,
            seed,
            deck_name,
            mode,
            ai_error: None,
        };
        if local.mode.is_ai() {
            local.table.set_names(vec![None, Some("AI".into())]);
        }
        let update = local.update();
        let lobby = local.lobby();
        let previous = replace(&mut current, Current::Local(Box::new(local)));
        (self.emit)(update);
        (self.emit_event)(TableEvent::Lobby(lobby));
        drop(current);
        leave_link(previous);
        Ok(session)
    }

    /// Start a two-seat table. The transport supplies each accepted link,
    /// including reconnects, through the receiver. Use a bounded channel to
    /// avoid queuing an unbounded number of incoming links.
    pub fn host(
        &self,
        links: Receiver<impl Link + 'static>,
        settings: HostSettings,
    ) -> Result<SessionId, SaveError> {
        let directory = self.directory()?;
        let mut table = Table::new(2);
        table.game_match.starting_life = settings.starting_life;
        table.game_match.starting_hand_size = settings.starting_hand_size;
        for player in &mut table.players {
            player.life = settings.starting_life;
        }
        let seed = RandomState::new().hash_one(0_u8);
        let log = Log::new(&table);
        let save = Save::create(directory, settings, &table, seed)?;
        self.open_host(self.lock(), links, save, table, log, Chance::fresh(seed))
    }

    /// Start a guest session. Its first view arrives after the handshake.
    /// The connector is reused to redial after an interrupted connection.
    pub fn join<L: Link + 'static>(
        &self,
        connect: impl FnMut() -> Result<L, LinkError> + Send + 'static,
        name: impl Into<String>,
        secret: impl Into<String>,
    ) -> SessionId {
        let (guest, events) = dial_guest(connect, name.into(), secret.into(), WIRE_HASH);
        self.open_guest(guest, events, None)
    }

    /// Wait for Welcome before replacing the current table. A rejected invite
    /// leaves the old session and its action references intact.
    pub fn join_checked<L: Link + 'static>(
        &self,
        connect: impl FnMut() -> Result<L, LinkError> + Send + 'static,
        name: String,
        secret: String,
    ) -> Result<SessionId, LinkError> {
        self.join_checked_with_wire(connect, name, secret, WIRE_HASH, |_| Ok(()))
    }

    pub(super) fn join_checked_with_wire<L: Link + 'static>(
        &self,
        connect: impl FnMut() -> Result<L, LinkError> + Send + 'static,
        name: String,
        secret: String,
        wire: &str,
        before_open: impl FnOnce(&str) -> Result<(), LinkError>,
    ) -> Result<SessionId, LinkError> {
        let (guest, events) = dial_guest(connect, name, secret, wire);
        let first = match events.recv() {
            Ok(event @ (Event::Joined { .. } | Event::Resumed { .. })) => event,
            Ok(Event::Mismatch(reason)) => {
                (self.emit_event)(TableEvent::VersionMismatch(reason.clone()));
                return Err(LinkError::Refused(reason));
            }
            Ok(Event::Failed(error)) if error != LinkError::Closed => return Err(error),
            _ => {
                return Err(LinkError::Refused(
                    "The host did not accept the invite.".into(),
                ));
            }
        };
        let (Event::Joined { host, .. } | Event::Resumed { host, .. }) = &first else {
            unreachable!("the handshake accepted the join");
        };
        if let Err(error) = before_open(host) {
            guest.disconnect();
            return Err(error);
        }
        Ok(self.open_guest(guest, events, Some(first)))
    }

    fn open_guest(&self, guest: Guest, events: Receiver<Event>, first: Option<Event>) -> SessionId {
        let mut current = self.lock();
        let session = self.ids.allocate();
        let guest = GuestSession::new(
            session,
            guest,
            Arc::clone(&self.emit),
            Arc::clone(&self.emit_event),
        );
        let previous = replace(&mut current, Current::Joined(guest));
        if let Some(Current::Joined(guest)) = current.as_ref() {
            guest.listen(first, events);
        }
        drop(current);
        leave_link(previous);
        session
    }

    /// Replay a save and listen for the original guest on the supplied links.
    pub fn resume(
        &self,
        id: &str,
        links: Receiver<impl Link + 'static>,
    ) -> Result<SessionId, SaveError> {
        let current = self.lock();
        if matches!(current.as_ref(), Some(Current::Hosted(host)) if host.is_table(id)) {
            return Err(
                io::Error::new(io::ErrorKind::AlreadyExists, "The table is already open.").into(),
            );
        }
        let (save, table, log, chance) = Save::open(self.directory()?, id)?;
        self.open_host(current, links, save, table, log, chance)
    }

    pub fn list_saved(&self) -> Result<Vec<SavedTable>, SaveError> {
        saves::list(self.directory()?)
    }

    /// Read the transport invite so the caller can rebuild the listener before resuming.
    pub fn saved_invite(&self, id: &str) -> Result<String, SaveError> {
        saves::invite(self.directory()?, id)
    }

    fn directory(&self) -> Result<&std::path::Path, SaveError> {
        self.directory
            .as_deref()
            .ok_or_else(|| io::Error::other("No table data directory was supplied.").into())
    }

    fn open_host(
        &self,
        mut current: MutexGuard<'_, Option<Current>>,
        links: Receiver<impl Link + 'static>,
        save: Save,
        table: Table,
        log: Log,
        chance: Chance,
    ) -> Result<SessionId, SaveError> {
        let invalid = |_: Refusal| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Could not prepare the hosted table.",
            )
        };
        if table.players.len() != 2 {
            return Err(invalid(Refusal::INVALID).into());
        }
        let table = PublishedTable::new(table, log, chance).map_err(invalid)?;
        let session = self.ids.allocate();
        let host = HostSession::new(
            session,
            table,
            save,
            Arc::clone(&self.emit),
            Arc::clone(&self.emit_event),
        )
        .map_err(invalid)?;
        let update = host.current();
        let link = update.view.table.as_ref().expect("hosted table view").link;
        let lobby = host.lobby();
        let previous = replace(&mut current, Current::Hosted(host));
        (self.emit)(update);
        (self.emit_event)(TableEvent::Link(link));
        (self.emit_event)(TableEvent::Lobby(lobby));
        if let Some(Current::Hosted(host)) = current.as_ref() {
            host.listen(links);
        }
        drop(current);
        leave_link(previous);
        Ok(session)
    }

    pub fn act(&self, action: TableAction) -> Result<(), Refusal> {
        self.send(TableRequest::Action(action))
    }

    /// Takes a local click. Joined sessions relay it to the host, which
    /// supplies the authenticated seat.
    pub fn answer(&self, answer: Answer) -> Result<(), Refusal> {
        self.send(TableRequest::Answer(TableAnswerRequest { answer }))
    }

    /// Open a prompt for one seat on the authoritative table.
    pub fn open_prompt(
        &self,
        seat: Seat,
        prompt: PromptState,
        on_done: impl Fn(&PromptState) -> Result<Action, Refusal> + Send + Sync + 'static,
    ) -> Result<(), Refusal> {
        self.open_with(seat, |_| Ok(prompt), on_done)
    }

    /// Build a sort using the latest library under the same lock that opens it.
    pub fn open_library_prompt(
        &self,
        seat: Seat,
        title: String,
        flow: Flow,
        count: u16,
        on_done: impl Fn(&PromptState) -> Result<Action, Refusal> + Send + Sync + 'static,
    ) -> Result<(), Refusal> {
        self.open_with(
            seat,
            |table| PromptState::library_sort(table, seat, title, flow, count),
            on_done,
        )
    }

    fn open_with(
        &self,
        seat: Seat,
        build: impl FnOnce(&Table) -> Result<PromptState, Refusal>,
        on_done: impl Fn(&PromptState) -> Result<Action, Refusal> + Send + Sync + 'static,
    ) -> Result<(), Refusal> {
        let mut current = self.lock();
        match current.as_mut().ok_or(Refusal::Stale)? {
            Current::Local(solo) => {
                let state = build(solo.table.table())?;
                solo.table.open_prompt(seat, state, on_done, |_| Ok(()))?;
                (self.emit)(solo.update());
                Ok(())
            }
            Current::Hosted(host) => host.open_prompt(seat, build, on_done),
            Current::Joined(_) => Err(Refusal::Permission),
        }
    }

    fn send(&self, request: TableRequest) -> Result<(), Refusal> {
        let mut current = self.lock();
        match current.as_mut().ok_or(Refusal::Stale)? {
            Current::Local(local) => local.send(request, &self.emit, &self.emit_event),
            Current::Hosted(host) => {
                let apply = host.local_action();
                drop(current);
                apply(request)
            }
            Current::Joined(guest) => {
                let apply = guest.local_action();
                drop(current);
                apply(request)
            }
        }
    }

    pub(super) fn lobby(&self) -> Option<LobbyUpdate> {
        match self.lock().as_ref()? {
            Current::Local(solo) => Some(solo.lobby()),
            Current::Hosted(host) => Some(host.lobby()),
            Current::Joined(guest) => guest.lobby(),
        }
    }

    pub fn change_lobby(&self, request: TableLobbyRequest) -> Result<(), Refusal> {
        self.send(TableRequest::Lobby(request))
    }

    pub fn current(&self) -> Option<GameUpdate> {
        self.lock().as_ref().and_then(|current| match current {
            Current::Local(solo) => Some(solo.update()),
            Current::Hosted(host) => Some(host.current()),
            Current::Joined(guest) => guest.current(),
        })
    }

    /// Snapshot of the active manual table for bug reports: kind, latest view, decks, and
    /// `vellum_table::save` bytes when the local session owns the table.
    pub fn current_report(&self) -> Option<TableReportSnapshot> {
        self.lock().as_ref().map(|current| match current {
            Current::Local(local) => local.report(),
            Current::Hosted(host) => {
                let (update, decks, save) = host.report_snapshot();
                TableReportSnapshot {
                    kind: "hosted",
                    update: Some(update),
                    decks,
                    save,
                    reopenable: false,
                }
            }
            Current::Joined(guest) => TableReportSnapshot {
                kind: "joined",
                update: guest.current(),
                decks: Vec::new(),
                save: None,
                reopenable: false,
            },
        })
    }

    #[cfg(debug_assertions)]
    pub(super) fn cut_host_for_test(&self) {
        let old = {
            let mut current = self.lock();
            if let Some(Current::Hosted(host)) = current.as_ref() {
                host.cut_link_for_test();
                current.take()
            } else {
                None
            }
        };
        drop(old);
    }

    pub(super) fn is_joined(&self) -> bool {
        matches!(self.lock().as_ref(), Some(Current::Joined(_)))
    }

    /// Close on app exit so the other seat can reconnect.
    pub(super) fn disconnect(&self) {
        let old = self.lock().take();
        drop(old);
    }

    pub fn leave(&self) {
        let stopped = {
            let mut current = self.lock();
            let old = current.take();
            let departure = old.as_ref().and_then(Current::stop);
            if matches!(&old, Some(Current::Hosted(host)) if host.link_state() != LinkState::Left)
                || matches!(&departure, Some(Departure::Guest(_)))
            {
                (self.emit_event)(TableEvent::Link(LinkState::Left));
            }
            Stopped {
                departure,
                session: old,
            }
        };
        leave_link(stopped);
    }

    fn lock(&self) -> MutexGuard<'_, Option<Current>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn dial_guest<L: Link + 'static>(
    connect: impl FnMut() -> Result<L, LinkError> + Send + 'static,
    name: String,
    secret: String,
    wire: &str,
) -> (Guest, Receiver<Event>) {
    let hello = Hello {
        wire: wire.into(),
        name,
        secret,
    };
    let mut guest = guest::join(connect, hello, guest::REDIAL_DELAY, PING_INTERVAL);
    let events = guest.take_events().expect("new guest has events");
    (guest, events)
}

fn replace(current: &mut Option<Current>, next: Current) -> Stopped {
    let old = current.replace(next);
    let departure = old.as_ref().and_then(Current::stop);
    Stopped {
        departure,
        session: old,
    }
}

fn leave_link(stopped: Stopped) {
    match stopped.departure {
        Some(Departure::Host(sender)) => {
            let _ = sender.leave();
        }
        Some(Departure::Guest(guest)) => drop(guest),
        None => {}
    }
    // Drop the old session only after its link has closed so joining its worker cannot deadlock.
    drop(stopped.session);
}
