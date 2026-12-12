//! The table lobby, deck picker and start screen's table-entry controls.

mod entries;
mod view;

pub use crate::manual::lobby::Page;
pub use entries::EntryMessage;

use kit_scene::{Context, Feature};
use kit_ui::element::Element;
use vellum_messages::Msg;
use vellum_protocol::SessionError;
use vellum_protocol::ipc::decks::{DeckImportReply, DeckImportRequest, SavedDeck};
use vellum_protocol::ipc::{LobbyChange, LobbySettings, TableLink};

use crate::manual::lobby::{self, DeckPanel, Lobby};
use crate::screens::table_entries::TableEntries;

pub use view::{Inputs, SHORTCUTS, shortcut};

/// The lobby and table-entry controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Entry(EntryMessage),
    Assists,
    Game,
    ConfirmLeave,
    Back,
    /// Open the deck picker on the saved decks ('Change').
    Change,
    ChooseOpponent,
    /// Open the deck picker on the field a decklist is pasted into ('Paste decklist').
    Paste,
    /// Load the saved deck at this index of the deck picker's list.
    Pick(u16),
    /// Read the pasted decklist, save it under the name typed and load it ('Import').
    Import {
        name: String,
        text: String,
    },
    /// Close the deck picker.
    ClosePicker,
    /// Open the sideboard swap, or close it.
    Sideboard,
    /// Unload the loaded deck.
    Unload,
    /// A change computed from the session's current lobby view.
    ChangeLobby(LobbyChange),
    /// Ask for the starting life and hand size the host's fields hold.
    SaveSettings(Option<LobbySettings>),
    /// Copy the host's invite.
    CopyInvite,
    /// Leave the table and go back to the start screen.
    Leave,
    LinkError(Option<String>),
    Refused,
    SavedDecks(Result<Vec<SavedDeck>, SessionError>),
    ImportedDeck(Result<DeckImportReply, SessionError>),
    Reset,
}

#[derive(Debug, Default)]
pub struct State {
    pub lobby: Lobby,
    pub entries: TableEntries,
    /// Session replies are ordered. A list from a previous visit can arrive
    /// after the player has already opened Multiplayer again.
    pending_lists: usize,
}

pub enum Command {
    Change(LobbyChange),
    SavedTables,
    Host { name: String, link: TableLink },
    Join { invite: String, name: String },
    Resume(String),
    SavedDecks,
    Import(DeckImportRequest),
}

pub enum Request {
    OpenLobby,
    CopyInvite,
    Leave,
    ClearFields(&'static [&'static str]),
}

type Effects<'a> = Context<'a, Command, Request>;

pub struct LobbyScreen;

impl Feature for LobbyScreen {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = view::ViewKey;
    type Command = Command;
    type Request = Request;

    fn update(state: &mut State, message: &Message, effects: &mut Effects<'_>) -> bool {
        let lobby = &mut state.lobby;
        match message {
            Message::Entry(message) => return entries::update(state, message, effects),
            Message::Assists => lobby.page = Page::Assists,
            Message::Game => lobby.page = Page::Game,
            Message::ConfirmLeave => lobby.page = Page::ConfirmLeave,
            Message::Back => {
                if lobby.page == Page::Game {
                    clear_settings(effects);
                }
                lobby.page = Page::Overview;
            }
            Message::Change | Message::ChooseOpponent | Message::Paste => {
                let panel = match message {
                    Message::ChooseOpponent => DeckPanel::Opponent,
                    Message::Paste => DeckPanel::Paste,
                    _ => DeckPanel::Saved,
                };
                lobby.page = Page::Deck(panel);
                lobby.deck_error = None;
                if panel != DeckPanel::Paste {
                    lobby.saved.clear();
                    effects.command(Command::SavedDecks);
                }
            }
            Message::ClosePicker => lobby.page = Page::Overview,
            Message::Pick(at) => return pick_deck(lobby, effects, *at),
            Message::Import { name, text }
                if !name.is_empty() && !text.trim().is_empty() && !lobby.importing =>
            {
                lobby.importing = true;
                lobby.deck_error = None;
                effects.command(Command::Import(DeckImportRequest {
                    name: name.clone(),
                    text: Some(text.clone()),
                    cod: None,
                }));
            }
            Message::Sideboard => {
                lobby.page = if lobby.page == Page::Sideboard {
                    Page::Overview
                } else {
                    Page::Sideboard
                };
            }
            Message::ChangeLobby(change) => send(lobby, effects, change.clone()),
            Message::Unload => {
                lobby.deck_name = None;
                lobby.page = Page::Overview;
                send(
                    lobby,
                    effects,
                    LobbyChange::LoadDeck {
                        main: Vec::new(),
                        side: Vec::new(),
                    },
                );
            }
            Message::SaveSettings(Some(settings)) => {
                clear_settings(effects);
                send(
                    lobby,
                    effects,
                    LobbyChange::Settings {
                        settings: *settings,
                    },
                );
            }
            Message::CopyInvite => {
                effects.request(Request::CopyInvite);
                return false;
            }
            Message::Leave => {
                effects.request(Request::Leave);
                return false;
            }
            Message::LinkError(error) => lobby.link_error.clone_from(error),
            Message::Refused => lobby.error = Some(Msg::screen_lobby_refused()),
            Message::SavedDecks(saved)
                if matches!(
                    lobby.page,
                    Page::Deck(DeckPanel::Saved | DeckPanel::Opponent)
                ) =>
            {
                match saved {
                    Ok(saved) => lobby.saved.clone_from(saved),
                    Err(error) => lobby.deck_error = Some(lobby::deck_error(error)),
                }
            }
            Message::ImportedDeck(imported) if lobby.importing => match imported {
                Ok(deck) => load_deck(lobby, effects, deck.clone()),
                Err(error) => {
                    lobby.importing = false;
                    lobby.deck_error = Some(lobby::deck_error(error));
                }
            },
            Message::Reset => {
                *lobby = Lobby::new();
                clear_settings(effects);
                effects.request(Request::ClearFields(&[lobby::DECK_NAME, lobby::DECKLIST]));
            }
            Message::Import { .. }
            | Message::SavedDecks(_)
            | Message::ImportedDeck(_)
            | Message::SaveSettings(None) => {
                return false;
            }
        }
        true
    }

    fn view_key(_: &State, inputs: &Inputs<'_>) -> Self::ViewKey {
        view::key(inputs)
    }

    fn view(state: &State, inputs: Inputs<'_>) -> Element {
        view::render(&state.lobby, inputs)
    }
}

fn clear_settings(effects: &mut Effects<'_>) {
    effects.request(Request::ClearFields(&[
        lobby::STARTING_LIFE,
        lobby::STARTING_HAND_SIZE,
    ]));
}

fn send(lobby: &mut Lobby, effects: &mut Effects<'_>, change: LobbyChange) {
    lobby.error = None;
    effects.command(Command::Change(change));
}

fn pick_deck(lobby: &mut Lobby, effects: &mut Effects<'_>, at: u16) -> bool {
    let Some(saved) = lobby.saved.get(usize::from(at)) else {
        return false;
    };
    match lobby.page {
        Page::Deck(DeckPanel::Opponent) => {
            let name = saved.deck.name.clone();
            lobby.page = Page::Overview;
            send(lobby, effects, LobbyChange::AiDeck { name });
        }
        Page::Deck(DeckPanel::Saved) => load_deck(lobby, effects, saved.deck.clone()),
        _ => return false,
    }
    true
}

fn load_deck(lobby: &mut Lobby, effects: &mut Effects<'_>, deck: DeckImportReply) {
    effects.request(Request::ClearFields(&[lobby::DECK_NAME, lobby::DECKLIST]));
    lobby.deck_name = Some(deck.name);
    lobby.page = Page::Overview;
    lobby.importing = false;
    send(
        lobby,
        effects,
        LobbyChange::LoadDeck {
            main: deck.main,
            side: deck.side,
        },
    );
}
