//! The linked table commands shared by Tauri and the local HTTP server.

mod incoming;
#[cfg(feature = "iroh")]
mod remote;

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use vellum_link::{Invite, LinkError, TcpHost, TcpLink};
#[cfg(feature = "iroh")]
use vellum_link_iroh::RelayChoice;
use vellum_messages::Msg;
use vellum_protocol::ipc::{
    LobbyChange, LobbyUpdate, Platform, SavedTable, TableActReply, TableConnectionError,
    TableHostReply, TableHostRequest, TableJoinRequest, TableLink, TableLobbyRequest, TableRefused,
    TableResumeRequest, TableSettings, TableSoloRequest,
};
use vellum_protocol::prompt::MsgText;
use vellum_protocol::protocol::{Answer, TableAction};
use vellum_protocol::{GameUpdate, SessionId, SessionIds};

use crate::{HostSettings, TableEvent, TableSessions};
use incoming::{Incoming, MemoryInvite};

pub use incoming::MemoryInvites;

// Hosted saves use hexadecimal IDs. Each profile has one resumable guest seat.
const JOINED_TABLE_ID: &str = "joined";

#[derive(Serialize, Deserialize)]
struct JoinedTable {
    request: TableJoinRequest,
    host: String,
}

pub struct TableConnections {
    // Drop the listener before the session so HostSession's accept loop wakes at once.
    // Serialize changing the current table with replacing its listener. Table
    // actions and views use the session's own locks.
    listener: Mutex<Option<Incoming>>,
    tables: TableSessions,
    data_dir: PathBuf,
    memory: Option<MemoryInvites>,
    #[cfg(feature = "iroh")]
    iroh_loopback: bool,
}

impl TableConnections {
    pub fn new(
        ids: SessionIds,
        data_dir: PathBuf,
        emit: impl Fn(GameUpdate) + Send + Sync + 'static,
        emit_event: impl Fn(TableEvent) + Send + Sync + 'static,
    ) -> Self {
        Self {
            tables: TableSessions::with_data_dir(ids, &data_dir, emit).with_events(emit_event),
            data_dir,
            memory: None,
            #[cfg(feature = "iroh")]
            iroh_loopback: false,
            listener: Mutex::default(),
        }
    }

    /// Enable in-process links for two separate views in the HTTP server.
    /// The server supports local links even if its build includes iroh.
    #[must_use]
    pub fn for_server(mut self, memory: MemoryInvites) -> Self {
        self.memory = Some(memory);
        self
    }

    /// Host iroh endpoints on loopback with discovery and relays disabled for offline tests.
    #[cfg(feature = "iroh")]
    #[must_use]
    pub fn with_iroh_loopback(mut self) -> Self {
        self.iroh_loopback = true;
        self
    }

    pub fn solo(&self, request: TableSoloRequest) -> Result<SessionId, TableRefused> {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        let session = self.tables.solo(request.deck).map_err(TableRefused::from)?;
        *listener = None;
        Ok(session)
    }

    pub fn lobby(&self, request: TableLobbyRequest) -> Result<Option<LobbyUpdate>, TableRefused> {
        match request.change {
            LobbyChange::View => return Ok(self.tables.lobby()),
            LobbyChange::Solo | LobbyChange::Ai => {
                let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
                if request.change == LobbyChange::Ai {
                    self.tables.ai_lobby()?;
                } else {
                    self.tables.solo_lobby()?;
                }
                *listener = None;
            }
            LobbyChange::AiDeck { name } => {
                let deck = crate::decks::Decks::new(self.data_dir.join("decks"))
                    .load(&name)
                    .map_err(|_| vellum_table::Refusal::INVALID)?;
                self.tables.load_ai_deck(deck)?;
            }
            _ => self.tables.change_lobby(request)?,
        }
        Ok(None)
    }

    pub fn act(&self, action: TableAction) -> TableActReply {
        self.tables.act(action).into()
    }

    pub fn answer(&self, answer: Answer) -> TableActReply {
        self.tables.answer(answer).into()
    }

    #[cfg(debug_assertions)]
    pub fn open_test_sort(&self) -> TableActReply {
        use crate::prompt::PromptState;
        use vellum_table::action::Flow;
        use vellum_table::assist::text::{Flow as Effect, flow_result};
        use vellum_table::{Refusal, Seat};

        self.tables
            .open_library_prompt(Seat(0), "Scry".into(), Flow::Scry, 2, |state| {
                let PromptState::Sort(sort) = state else {
                    return Err(Refusal::INVALID);
                };
                flow_result(Effect::Scry(2), sort.cards(), &sort.choice())
            })
            .into()
    }

    pub fn current(&self) -> Option<GameUpdate> {
        self.tables.current()
    }

    pub fn current_report(&self) -> Option<crate::TableReportSnapshot> {
        self.tables.current_report()
    }

    pub fn resume_local_file(&self, path: &Path) -> Result<SessionId, TableConnectionError> {
        self.tables.resume_local_file(path).map_err(error)
    }

    pub fn leave(&self) -> Result<(), TableConnectionError> {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        if self.tables.is_joined() {
            match fs::remove_file(self.joined_path()) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(cause) => return Err(error(cause)),
            }
        }
        self.tables.leave();
        *listener = None;
        Ok(())
    }

    /// Shut down on quit while keeping the table available to resume.
    pub fn shutdown(&self) {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        *listener = None;
        self.tables.disconnect();
    }

    pub fn host(
        &self,
        platform: Platform,
        request: TableHostRequest,
    ) -> Result<TableHostReply, TableConnectionError> {
        check_hosting(platform)?;
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        let (incoming, links, invite) = match request.link {
            TableLink::Local => {
                let (host, invite) = TcpHost::listen().map_err(error)?;
                let (incoming, links) = Incoming::tcp(host).map_err(error)?;
                (incoming, links, ConnectionInvite::from(invite))
            }
            TableLink::Memory => {
                let invite = MemoryInvite::new();
                let (incoming, links) = self.memory()?.listen(&invite).map_err(error)?;
                (incoming, links, ConnectionInvite::Memory(invite))
            }
            TableLink::Iroh => {
                self.check_internet()?;
                #[cfg(feature = "iroh")]
                {
                    let relay = if self.iroh_loopback {
                        RelayChoice::Disabled
                    } else {
                        self.settings()?
                            .relay
                            .map_or(RelayChoice::Default, RelayChoice::Url)
                    };
                    let (host, invite) = remote::open(&self.data_dir, relay).map_err(error)?;
                    let (incoming, links) = remote::incoming(host);
                    (incoming, links, ConnectionInvite::from(invite))
                }
                #[cfg(not(feature = "iroh"))]
                return Err(refuse(Msg::error_table_no_internet()));
            }
        };
        let invite_text = invite.text();
        let mut settings = HostSettings::new(request.settings.name, &invite_text, invite.secret()?);
        if let Some(life) = request.settings.starting_life {
            settings.starting_life = life;
        }
        if let Some(hand_size) = request.settings.starting_hand_size {
            settings.starting_hand_size = hand_size;
        }
        self.tables.host(links, settings).map_err(error)?;
        *listener = Some(incoming);
        Ok(TableHostReply {
            invite: invite_text,
        })
    }

    pub fn join(&self, request: TableJoinRequest) -> Result<SessionId, TableConnectionError> {
        self.join_with_wire(request, vellum_protocol::WIRE_HASH)
    }

    #[cfg(debug_assertions)]
    pub fn join_mismatched_for_test(
        &self,
        request: TableJoinRequest,
    ) -> Result<SessionId, TableConnectionError> {
        self.join_with_wire(request, "different test wire")
    }

    #[cfg(debug_assertions)]
    pub fn cut_host_for_test(&self) {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        // Close admission before cutting the connection so the guest cannot redial
        // until the host resumes the saved table.
        *listener = None;
        self.tables.cut_host_for_test();
    }

    fn join_with_wire(
        &self,
        request: TableJoinRequest,
        wire: &str,
    ) -> Result<SessionId, TableConnectionError> {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        let session = self.connect_guest(request, wire)?;
        *listener = None;
        Ok(session)
    }

    fn connect_guest(
        &self,
        request: TableJoinRequest,
        wire: &str,
    ) -> Result<SessionId, TableConnectionError> {
        let invite = ConnectionInvite::parse(request.invite.trim())
            .map_err(|_| refuse(Msg::error_table_invalid_invite()))?;
        let secret = invite.secret()?;
        let name = request.name.clone();
        let save = |host: &str| {
            write_profile_json(
                &self.joined_path(),
                &JoinedTable {
                    request,
                    host: host.into(),
                },
            )
            .map_err(|cause| LinkError::Io(format!("Could not save the joined table: {cause}")))
        };
        match invite {
            ConnectionInvite::Link(invite @ Invite::Local { .. }) => {
                self.tables.join_checked_with_wire(
                    move || TcpLink::connect(&invite),
                    name,
                    secret,
                    wire,
                    save,
                )
            }
            ConnectionInvite::Memory(invite) => {
                let registry = self.memory()?.clone();
                self.tables.join_checked_with_wire(
                    move || registry.connect(&invite),
                    name,
                    secret,
                    wire,
                    save,
                )
            }
            ConnectionInvite::Link(invite @ Invite::Remote(_)) => {
                self.check_internet()?;
                #[cfg(feature = "iroh")]
                {
                    let connect = remote::connector(&self.data_dir, invite).map_err(error)?;
                    self.tables
                        .join_checked_with_wire(connect, name, secret, wire, save)
                }
                #[cfg(not(feature = "iroh"))]
                {
                    let _ = invite;
                    return Err(refuse(Msg::error_table_no_internet()));
                }
            }
        }
        .map_err(error)
    }

    pub fn resume(
        &self,
        platform: Platform,
        request: &TableResumeRequest,
    ) -> Result<TableHostReply, TableConnectionError> {
        let mut listener = self.listener.lock().unwrap_or_else(PoisonError::into_inner);
        if request.id == JOINED_TABLE_ID {
            let joined = self
                .joined()?
                .ok_or_else(|| refuse(Msg::error_table_joined_not_found()))?;
            let invite = joined.request.invite.clone();
            self.connect_guest(joined.request, vellum_protocol::WIRE_HASH)?;
            *listener = None;
            return Ok(TableHostReply { invite });
        }
        check_hosting(platform)?;
        let (id, invite_text) = self.saved_table(&request.id)?;
        let (incoming, links) = match ConnectionInvite::parse(&invite_text)? {
            ConnectionInvite::Link(invite @ Invite::Local { .. }) => {
                Incoming::tcp(TcpHost::resume(&invite).map_err(error)?)
            }
            ConnectionInvite::Memory(invite) => self.memory()?.listen(&invite),
            ConnectionInvite::Link(invite @ Invite::Remote(_)) => {
                self.check_internet()?;
                #[cfg(feature = "iroh")]
                {
                    Ok(remote::incoming(
                        remote::resume(&self.data_dir, &invite).map_err(error)?,
                    ))
                }
                #[cfg(not(feature = "iroh"))]
                {
                    let _ = invite;
                    return Err(refuse(Msg::error_table_no_internet()));
                }
            }
        }
        .map_err(error)?;
        self.tables.resume(&id, links).map_err(error)?;
        *listener = Some(incoming);
        Ok(TableHostReply {
            invite: invite_text,
        })
    }

    /// The id and invite of the saved table that `id_or_invite` names, by its id or by its
    /// invite text. A library that took over after the app updated itself while a hosted
    /// table's lobby was open knows only the invite the lobby showed, and reopens the table
    /// with it, so that the guest's copy of the invite still works.
    fn saved_table(&self, id_or_invite: &str) -> Result<(String, String), TableConnectionError> {
        let missing = match self.tables.saved_invite(id_or_invite) {
            Ok(invite) => return Ok((id_or_invite.to_owned(), invite)),
            Err(missing) => missing,
        };
        let saved = self.tables.list_saved().map_err(error)?;
        (saved.into_iter())
            .find_map(|table| {
                let invite = self.tables.saved_invite(&table.id).ok()?;
                (invite == id_or_invite).then_some((table.id, invite))
            })
            .ok_or_else(|| error(missing))
    }

    pub fn saved(&self, platform: Platform) -> Result<Vec<SavedTable>, TableConnectionError> {
        let mut tables = if matches!(platform, Platform::Ios | Platform::Android) {
            Vec::new()
        } else {
            self.tables.list_saved().map_err(error)?
        };
        match self.joined() {
            Ok(Some(joined)) => tables.insert(
                0,
                SavedTable {
                    id: JOINED_TABLE_ID.into(),
                    host: joined.host,
                    guest: Some(joined.request.name),
                    unreadable: None,
                },
            ),
            Ok(None) => {}
            Err(error) if tables.is_empty() => return Err(error),
            Err(error) => eprintln!("Cannot read joined table: {}", MsgText(&error.reason)),
        }
        Ok(tables)
    }

    fn joined(&self) -> Result<Option<JoinedTable>, TableConnectionError> {
        match File::open(self.joined_path()) {
            Ok(file) => serde_json::from_reader(io::BufReader::new(file))
                .map(Some)
                .map_err(error),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(cause) => Err(error(cause)),
        }
    }

    fn joined_path(&self) -> PathBuf {
        self.data_dir.join("joined-table.json")
    }

    pub fn settings(&self) -> Result<TableSettings, TableConnectionError> {
        match File::open(self.settings_path()) {
            Ok(file) => serde_json::from_reader(io::BufReader::new(file)).map_err(error),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(TableSettings::default()),
            Err(cause) => Err(error(cause)),
        }
    }

    pub fn set_settings(&self, settings: &TableSettings) -> Result<(), TableConnectionError> {
        if let Some(relay) = &settings.relay {
            validate_relay(relay)?;
        }
        write_profile_json(&self.settings_path(), settings).map_err(error)
    }

    fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    fn memory(&self) -> Result<&MemoryInvites, TableConnectionError> {
        self.memory
            .as_ref()
            .ok_or_else(|| refuse(Msg::error_table_no_memory()))
    }

    fn check_internet(&self) -> Result<(), TableConnectionError> {
        if self.memory.is_some() || !cfg!(feature = "iroh") {
            return Err(refuse(Msg::error_table_no_internet()));
        }
        Ok(())
    }
}

fn check_hosting(platform: Platform) -> Result<(), TableConnectionError> {
    if matches!(platform, Platform::Ios | Platform::Android) {
        return Err(refuse(Msg::error_table_no_hosting()));
    }
    Ok(())
}

fn validate_relay(text: &str) -> Result<(), TableConnectionError> {
    let valid = url::Url::parse(text).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    });
    if valid {
        Ok(())
    } else {
        Err(refuse(Msg::error_table_invalid_relay()))
    }
}

/// Writes a profile file, reporting a failure as a failed write of kind `table` as well as
/// returning it.
fn write_profile_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    write_profile_file(path, value).inspect_err(|error| {
        vellum_session::journal::write_failed("table", &format!("{}: {error}", path.display()));
    })
}

fn write_profile_file(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("the profile file has no folder"))?;
    fs::create_dir_all(directory)?;
    let mut pending = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut pending, value)?;
    pending.as_file().sync_all()?;
    pending.persist(path)?;
    Ok(())
}

/// A failure of the machine or the link, whose own description is data.
fn error(error: impl std::fmt::Display) -> TableConnectionError {
    TableConnectionError::from_error(error)
}

/// A refusal this crate words itself.
fn refuse(reason: Msg) -> TableConnectionError {
    TableConnectionError { reason }
}

enum ConnectionInvite {
    Link(Invite),
    Memory(MemoryInvite),
}

impl From<Invite> for ConnectionInvite {
    fn from(value: Invite) -> Self {
        Self::Link(value)
    }
}

impl ConnectionInvite {
    fn parse(text: &str) -> Result<Self, TableConnectionError> {
        if let Some(invite) = MemoryInvite::parse(text).map_err(error)? {
            return Ok(Self::Memory(invite));
        }
        text.parse::<Invite>().map(Self::Link).map_err(error)
    }

    fn text(&self) -> String {
        match self {
            Self::Link(invite) => invite.to_string(),
            Self::Memory(invite) => invite.text(),
        }
    }

    fn secret(&self) -> Result<String, TableConnectionError> {
        match self {
            Self::Link(Invite::Local { secret, .. }) => Ok(secret.clone()),
            Self::Memory(invite) => Ok(invite.secret().to_owned()),
            #[cfg(feature = "iroh")]
            Self::Link(invite @ Invite::Remote(_)) => remote::secret(invite).map_err(error),
            #[cfg(not(feature = "iroh"))]
            Self::Link(Invite::Remote(_)) => Err(refuse(Msg::error_table_no_internet())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_cannot_host_or_resume_tables() {
        for platform in [Platform::Ios, Platform::Android] {
            let directory = tempfile::tempdir().unwrap();
            let tables = TableConnections::new(
                SessionIds::default(),
                directory.path().into(),
                |_| {},
                |_| {},
            );
            let result = tables.host(
                platform,
                TableHostRequest {
                    link: TableLink::Local,
                    settings: vellum_protocol::ipc::TableHostSettings {
                        name: "Host".into(),
                        starting_life: None,
                        starting_hand_size: None,
                    },
                },
            );
            assert_eq!(result.unwrap_err().reason, Msg::error_table_no_hosting());
            let result = tables.resume(
                platform,
                &TableResumeRequest {
                    id: "missing".into(),
                },
            );
            assert_eq!(result.unwrap_err().reason, Msg::error_table_no_hosting());
            assert!(tables.current().is_none());
        }
    }
}
