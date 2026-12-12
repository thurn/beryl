//! Adapts lobby events and replies from the session to feature messages.

use app_screens::screens::{Screen, could_not_open, start::menu::Page};
use game_manual::features::{
    context_menu,
    lobby::{self, EntryMessage, Message},
};
use vellum_messages::Msg;
use vellum_protocol::SessionError;
use vellum_protocol::ipc::decks::{DeckImportReply, SavedDeck};
use vellum_protocol::ipc::{LobbyUpdate, TableRefused};

use super::Client;
use crate::command::Reply;

impl Client {
    pub(super) fn ask_saved_tables(&mut self) {
        // Keep the current visit while a connection is being attempted.
        // A refusal uncovers the form without requesting the same list again.
        if self.features.menu.is_some() && self.opening_table() {
            return;
        }
        let visible = self.features.screen == Screen::Start
            && matches!(
                self.menu_page(),
                None | Some(Page::Multiplayer | Page::TableForm(_))
            );
        self.update_lobby(&Message::Entry(EntryMessage::StartVisible(visible)));
    }

    pub(super) fn take_entry_reply(&mut self, reply: Reply) {
        let message = match reply {
            Reply::TableSaved(saved) => {
                EntryMessage::SavedTables(saved.map_err(|reason| self.words.format(&reason)))
            }
            Reply::TableOpen(Ok(())) => {
                if let Some(menu) = &mut self.features.menu {
                    menu.table_opened();
                }
                EntryMessage::TableOpened
            }
            Reply::TableOpen(Err(reason)) => return self.table_failed(self.words.format(&reason)),
            _ => return,
        };
        if self.update_lobby(&Message::Entry(message)) {
            self.show_screen();
        }
    }

    pub(super) fn table_failed(&mut self, reason: String) {
        if self.opening_table() {
            self.features.screen = Screen::Start;
        }
        self.update_lobby(&Message::Entry(EntryMessage::EntryError(reason)));
        self.show_screen();
    }

    pub(super) fn table_error(&mut self, reason: &Msg) {
        self.show_table_error(self.words.format(reason));
    }

    /// Shows `reason` on the join form while a table is opening, or else in the lobby.
    pub(super) fn show_table_error(&mut self, reason: String) {
        let message = if self.features.screen == Screen::Start || self.opening_table() {
            Message::Entry(EntryMessage::EntryError(reason))
        } else {
            Message::LinkError(Some(reason))
        };
        self.update_lobby(&message);
        self.show_screen();
    }

    pub(super) fn take_lobby_reply(
        &mut self,
        reply: Result<Option<Box<LobbyUpdate>>, TableRefused>,
    ) {
        match reply {
            Ok(Some(update)) => self.take_lobby(*update),
            Ok(None) => {}
            Err(_) if self.opening_table() => self.table_failed(could_not_open(&self.words)),
            Err(_) => {
                self.update_lobby(&Message::Refused);
                self.show_screen();
            }
        }
    }

    /// Both keyboard and controller bindings respect the current page.
    pub(super) fn lobby_shortcut(&self, id: &str) -> Option<Message> {
        let view = self.features.lobby_view.as_ref();
        let message = lobby::shortcut(id, view)?;
        if self.features.menu.is_none() {
            return Some(message);
        }
        if self.features.lobby().lobby.page != lobby::Page::Overview {
            return None;
        }
        if message == Message::Leave {
            return Some(Message::ConfirmLeave);
        }
        view.map(|_| message)
    }

    pub(super) fn take_lobby(&mut self, update: LobbyUpdate) {
        // A bound shortcut does not target a retained element. A new snapshot
        // can reverse Ready or replace a seat between key down and key up.
        if self.features.screen == Screen::Lobby && self.features.lobby_view != update.view {
            self.cancel_menu_press();
            self.suppress_press();
        }
        match update.view {
            Some(view) => {
                if self
                    .features
                    .lobby_view
                    .as_ref()
                    .is_some_and(|old| old.you != view.you)
                {
                    self.update_lobby(&Message::Reset);
                }
                if view.seats.len() > 1 && view.seats.iter().all(|seat| seat.name.is_some()) {
                    self.update_lobby(&Message::LinkError(None));
                }
                self.features.lobby_view = Some(view);
                if self.features.screen == Screen::Table {
                    self.update_table_menu(&context_menu::Message::Close);
                    self.features.screen = Screen::Lobby;
                }
            }
            None if self.features.screen == Screen::Lobby => {
                self.update_lobby(&Message::Playing);
                self.features.screen = Screen::Table;
            }
            None => {}
        }
        self.show_screen();
    }

    pub(super) fn take_saved_decks(&mut self, saved: Result<Vec<SavedDeck>, SessionError>) {
        if self.update_lobby(&Message::SavedDecks(saved)) {
            self.show_screen();
        }
    }

    pub(super) fn take_imported_deck(&mut self, imported: Result<DeckImportReply, SessionError>) {
        if self.update_lobby(&Message::ImportedDeck(imported)) {
            self.show_screen();
        }
    }

    fn opening_table(&self) -> bool {
        self.features.screen == Screen::Lobby && self.features.lobby_view.is_none()
    }
}
