//! Projects manual Magic tables onto the game session's shared UI protocol.

mod ai;
mod assists;
mod auto_tap;
pub mod connections;
pub mod decks;
mod guest;
mod host;
pub mod lobby;
pub mod prompt;
pub mod publication;
pub mod refusal;
mod saves;
mod script;
pub mod sessions;
mod view;

pub use saves::HostSettings;
pub use sessions::{TableDeckSnapshot, TableEvent, TableReportSnapshot, TableSessions};
pub use vellum_protocol::ipc::SavedTable;
