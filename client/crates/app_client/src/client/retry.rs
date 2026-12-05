//! Joining a manual table again after the app updates itself.
//!
//! Two builds whose table protocols differ cannot play together, and the handshake refuses the
//! join with "Both players need the same version of Beryl." (`Input::VersionMismatch`). A build
//! that can update itself then asks its updater to check for a newer version. If it finds one,
//! the lobby says it is updating (`UpdateCheck::Updating`), the host swaps to the new library at
//! a moment when no table is connected, and the new library opens the same table again from the
//! handoff: the guest joins with the invite it used, and the host reopens its saved table with
//! the invite its lobby showed, so the guest's copy still works. If the updater finds nothing
//! newer (`UpdateCheck::Current`), the version message stays.

use beryl_messages::Msg;
use serde_json::{Map, Value, json};

use super::Client;
use game_manual::features::lobby::{EntryMessage, Message};

/// What the updater found after a version mismatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateCheck {
    /// A newer version is being downloaded or is ready, and the app will restart on it.
    Updating,
    /// The updater found nothing newer, or could not finish checking.
    Current,
}

/// The table to open again in the next version of the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reopen {
    /// Join the table with this invite under this name.
    Join { invite: String, name: String },
    /// Reopen the hosted table whose lobby showed this invite.
    Host { invite: String },
}

/// What a version mismatch leaves for an update to act on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Retry {
    /// The invite and name of the last join this client asked for.
    pub joined: Option<(String, String)>,
    /// The table to open again after an update, from the last version mismatch.
    pub reopen: Option<Reopen>,
    /// The mismatch's message, shown again if the updater finds nothing newer.
    pub reason: Option<String>,
}

/// The handoff key that names the table to open again.
const TABLE: &str = "table";

impl Client {
    /// The handshake refused the other player's version. Shows why, and remembers which table to
    /// open again if the app updates itself: the hosted table while its lobby is open, or else
    /// the last table joined.
    pub(super) fn version_mismatch(&mut self, reason: String) {
        let hosted = (self.features.lobby_view.as_ref()).and_then(|view| view.invite.clone());
        let retry = &mut self.features.retry;
        retry.reopen = match (hosted, &retry.joined) {
            (Some(invite), _) => Some(Reopen::Host { invite }),
            (None, Some((invite, name))) => Some(Reopen::Join {
                invite: invite.clone(),
                name: name.clone(),
            }),
            (None, None) => None,
        };
        retry.reason = Some(reason.clone());
        self.table_error(&Msg::literal(reason));
    }

    /// The updater's answer to a version mismatch: the updating line in place of the version
    /// message, or the version message again when there is nothing newer.
    pub(super) fn update_check(&mut self, check: UpdateCheck) {
        match check {
            UpdateCheck::Updating => self.table_error(&Msg::screen_lobby_updating()),
            UpdateCheck::Current => {
                self.features.retry.reopen = None;
                if let Some(reason) = self.features.retry.reason.take() {
                    self.table_error(&Msg::literal(reason));
                }
            }
        }
    }

    /// Writes the table to open again, if a version mismatch left one.
    pub(super) fn handoff_table(&self, handoff: &mut Map<String, Value>) {
        let table = match &self.features.retry.reopen {
            Some(Reopen::Join { invite, name }) => {
                json!({"join": {"invite": invite, "name": name}})
            }
            Some(Reopen::Host { invite }) => json!({"host": {"invite": invite}}),
            None => return,
        };
        handoff.insert(TABLE.to_owned(), table);
    }

    /// Opens the table that the previous library named in its handoff, as the player would
    /// from the start screen: joins it again, or reopens the hosted table.
    pub(super) fn reopen_table(&mut self, handoff: &Map<String, Value>) {
        let Some(table) = handoff.get(TABLE) else {
            return;
        };
        let text = |part: &Value, key: &str| {
            (part.get(key).and_then(Value::as_str))
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        if let Some(join) = table.get("join")
            && let (Some(invite), Some(name)) = (text(join, "invite"), text(join, "name"))
        {
            self.update_lobby(&Message::Entry(EntryMessage::Join));
            self.update_lobby(&Message::Entry(EntryMessage::OpenTable { name, invite }));
        } else if let Some(invite) = table.get("host").and_then(|host| text(host, "invite")) {
            self.update_lobby(&Message::Entry(EntryMessage::Reopen(invite)));
        }
    }
}
