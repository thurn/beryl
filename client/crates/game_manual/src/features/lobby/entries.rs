//! Opening and resuming tables from the start screen.

use super::{Command, Effects, Request, State};
use crate::manual::lobby::Lobby;
use crate::screens::table_entries::EntryMode;
use vellum_protocol::ipc::{LobbyChange, SavedTable, TableLink};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryMessage {
    /// Open a solo table's lobby, from the start screen.
    Solo,
    Ai,
    /// Open the start screen's form for hosting a table.
    Host,
    /// Toggle localhost hosting in the host form.
    LocalOnly,
    /// Open the start screen's form for joining a table.
    Join,
    /// Close the start screen's host or join form.
    CancelEntry,
    /// Host or join a table with what the open form holds.
    OpenTable {
        name: String,
        invite: String,
    },
    /// The save's identity stays stable across a refresh of the list.
    Resume(String),
    /// Resume the saved table with this id or invite text, as a library does that took over
    /// a hosted table's lobby when the app updated itself.
    Reopen(String),
    /// The start screen mounted or unmounted.
    StartVisible(bool),
    SavedTables(Result<Vec<SavedTable>, String>),
    TableOpened,
    EntryError(String),
}

pub(super) fn update(state: &mut State, message: &EntryMessage, effects: &mut Effects<'_>) -> bool {
    let entries = &mut state.entries;
    match message {
        EntryMessage::Host | EntryMessage::Join | EntryMessage::CancelEntry => {
            entries.mode = match message {
                EntryMessage::Host => Some(EntryMode::Host),
                EntryMessage::Join => Some(EntryMode::Join),
                _ => None,
            };
            entries.error = None;
        }
        EntryMessage::LocalOnly => entries.local_only = !entries.local_only,
        EntryMessage::OpenTable { name, invite } => {
            let command = match entries.mode {
                Some(EntryMode::Host) if !name.is_empty() => Command::Host {
                    name: name.clone(),
                    link: if entries.local_only {
                        TableLink::Local
                    } else {
                        TableLink::Iroh
                    },
                },
                Some(EntryMode::Join) if !name.is_empty() && !invite.is_empty() => Command::Join {
                    invite: invite.clone(),
                    name: name.clone(),
                },
                _ => return false,
            };
            open(state, effects, command);
        }
        EntryMessage::Resume(id) => {
            if !entries
                .saved
                .iter()
                .any(|row| row.id == *id && row.unreadable.is_none())
            {
                return false;
            }
            open(state, effects, Command::Resume(id.clone()));
        }
        EntryMessage::Reopen(id) => open(state, effects, Command::Resume(id.clone())),
        EntryMessage::Solo => open(state, effects, Command::Change(LobbyChange::Solo)),
        EntryMessage::Ai => open(state, effects, Command::Change(LobbyChange::Ai)),
        EntryMessage::StartVisible(visible) => {
            if *visible && !entries.asked {
                state.pending_lists += 1;
                effects.command(Command::SavedTables);
            }
            let changed = entries.asked != *visible;
            entries.asked = *visible;
            return changed;
        }
        EntryMessage::SavedTables(result) => {
            if state.pending_lists > 0 {
                state.pending_lists -= 1;
                if state.pending_lists != 0 || !entries.asked {
                    return false;
                }
            }
            entries.saved = result.as_ref().cloned().unwrap_or_default();
            entries.saved_error = result.as_ref().err().cloned();
        }
        EntryMessage::TableOpened => {
            entries.mode = None;
            // The lobby's first state may arrive before this answer.
            effects.command(Command::Change(LobbyChange::View));
        }
        EntryMessage::EntryError(error) => entries.error = Some(error.clone()),
    }
    true
}

fn open(state: &mut State, effects: &mut Effects<'_>, command: Command) {
    state.entries.error = None;
    state.lobby = Lobby::new();
    effects.command(command);
    effects.request(Request::OpenLobby);
}
