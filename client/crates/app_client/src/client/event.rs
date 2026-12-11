//! Events the host hands to the client.

use vellum_messages::Msg;
use vellum_protocol::card_records::CardRecords;
use vellum_protocol::ipc::LobbyUpdate;
use vellum_protocol::{AgentView, GameUpdate, SessionId};

use std::sync::Arc;

use crate::command::Reply;
use crate::settings::Settings;
use kit_base::data::Data;

/// One thing that has happened, passed to `Client::handle`.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Validated tuning data from the host.
    Data(Arc<Data>),
    /// Something failed that the player is told about with the failure notice.
    Failure(super::Failure),
    /// The host could not validate an edit. The last valid tuning remains active.
    DataError(String),
    /// A view from the session, boxed because it is far larger than every other input.
    Update(Box<GameUpdate>),
    /// The card store's records of every card and token the match can show, from which the
    /// client makes the match's list of faces (`Client::faces`) when the match loads. Boxed
    /// because it is far larger than every other input.
    Cards(Box<CardRecords>),
    Device(kit_ui::input::Input),
    /// The session's answer to a `SessionCommand`.
    Reply(Reply),
    /// The manual table's lobby changed (`TableEvent::Lobby`): its new state, or no lobby once
    /// the table's game has started. Boxed because it is far larger than most inputs.
    Lobby(Box<LobbyUpdate>),
    /// The linked table reported a failure (`TableEvent::Error`): the other player has a
    /// different version of Vellum, or the connection ended with a reason.
    TableError(Msg),
    /// The linked table refused the other player because the two builds speak different
    /// versions of the table protocol (`TableEvent::VersionMismatch`): the message to show.
    VersionMismatch(String),
    /// What the app's updater found after a version mismatch, which only a build that can
    /// update itself sends.
    UpdateCheck(super::retry::UpdateCheck),
    /// Whether an update of the app is on its way: the updater is downloading a newer version, or
    /// has one ready that the app is about to switch to. The start screen and the lobby show a
    /// turning spinner with "Updating" in their corner while it is. Only a build that can update
    /// itself sends it.
    Updating(bool),
    /// The app has just switched to a newer version of itself, whose release number (the update
    /// manifest's serial) is this. The start screen and the lobby say so for ten seconds.
    Updated(u64),
    /// The release number (the update manifest's serial) of the version that is running, which
    /// only a build that can update itself sends. The start screen and the lobby show it as "v412"
    /// in their corner while no update notice does.
    Version(u64),
    /// The player's saved settings, which the host hands over at startup.
    Settings(Settings),
    /// Search calibration chose a default effort for this processor and core count.
    Calibrated {
        level: u8,
        brand: String,
        cores: u32,
    },
    /// The agents a person may play, in the order they are offered (`vellum_session::agents`).
    /// The client shows the start screen when they arrive before any view of a game.
    Agents(Vec<AgentView>),
    /// The names of the recordings the testing screen lists, sorted. Only a tools build of the
    /// app sends it, so a release build's client has no testing screen to go to.
    Recordings(Vec<String>),
    /// Whether the host's telemetry has anywhere to send to. The client asks the Analytics
    /// question only once it has been told that it has; a build made without destinations
    /// never says so.
    Telemetry(bool),
    /// The receipts for bug reports the Worker has answered, oldest first, which the start
    /// screen lists.
    ReportReceipts(Vec<app_screens::screens::start::ReportReceipt>),
    /// The story catalog supplied by the host.
    Stories(Arc<[crate::stories::Source]>),
    /// The bug report asked for with `Request::SaveBug` was written, or why it was not.
    BugSaved(Result<(), String>),
    /// The game of this session stopped because its thread panicked, and the session forgot it.
    GameStopped(SessionId),
    /// A session started in the session thread, before its first view is emitted: `game` is the
    /// replay file's stem when the session writes one, and `resumed` is true when an existing
    /// game was resumed rather than started fresh.
    GameStarted {
        session: SessionId,
        game: Option<String>,
        resumed: bool,
    },
    /// The AI made a decision in the game of `session`, thinking for `think_ms` milliseconds
    /// with the time the animation throttle was on taken out, and answering `wall_ms` after the
    /// decision opened (`vellum_session::ai::AgentMove`). The app measures these per game; the
    /// client ignores them.
    AiMove {
        session: SessionId,
        think_ms: u64,
        wall_ms: u64,
    },
    /// Nothing changes. A thread other than the host's sends it to wake a host that sleeps until
    /// an event, so that the host looks at what the thread left for it (`Feed::wake`).
    Nudge,
}
