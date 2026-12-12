//! A story can see the lobby. Checking which choice reaches the session
//! requires changing the peer state in the middle of an edit or a press.

mod decks;

use super::{
    Client, DeviceInput, Input, Key, KeyCode, KeyPhase, LobbyChange, LobbyUpdate, Modifiers,
    Request, Role, SessionCommand, changes, client_on_start, commands, frame, has, lobby, paste,
    press, reads, table_update,
};
use app_screens::screens::start::{Message, menu::MenuAction};
use game_manual::features::lobby::{EntryMessage, Message as Table};
use kit_ui::element::Action;

fn connected(update: LobbyUpdate) -> Client {
    let mut client = client_on_start();
    client.dispatch(&Action::new(Message::Menu(MenuAction::Preview)));
    choose(&mut client, "Multiplayer");
    let entry = if update.view.as_ref().unwrap().ai {
        EntryMessage::Ai
    } else {
        EntryMessage::Solo
    };
    client.dispatch(&Action::new(Table::Entry(entry)));
    client.handle(Input::Lobby(Box::new(update)));
    let shown = frame(&mut client);
    assert!(has(&shown, Role::Region, "lobby"));
    assert!(!shown.menu_faces.is_empty());
    commands(&mut client);
    client
}

fn two_seats() -> LobbyUpdate {
    let mut update = lobby(true);
    let view = update.view.as_mut().unwrap();
    view.invite = Some(format!("vellum:{}", "a".repeat(160)));
    let mut guest = view.seats[0].clone();
    guest.seat.0 = 1;
    guest.name = Some("Sam".into());
    view.seats.push(guest);
    view.can_start = false;
    update
}

fn choose(client: &mut Client, label: &str) {
    press(client, Role::Button, label);
    frame(client);
}

fn key(client: &mut Client, code: KeyCode, phase: KeyPhase) {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code,
        phase,
        modifiers: Modifiers::default(),
    })));
}

fn back(client: &mut Client) {
    key(client, KeyCode::Escape, KeyPhase::Down);
    key(client, KeyCode::Escape, KeyPhase::Up);
    frame(client);
}

#[test]
fn a_guest_disconnect_keeps_the_hosts_edit_and_the_latest_untouched_value() {
    let mut update = two_seats();
    let mut client = connected(update.clone());
    while client.next_request().is_some() {}
    choose(&mut client, "Copy");
    let view = update.view.as_mut().unwrap();
    assert_eq!(
        client.next_request(),
        Some(Request::Copy(view.invite.clone().unwrap()))
    );
    choose(&mut client, "Start");
    assert!(changes(&mut client).is_empty());
    choose(&mut client, "Game");
    paste(&mut client, "starting life", "32");
    view.seats[1].name = None;
    view.settings.starting_hand_size = 6;
    let mut expected = view.settings;
    expected.starting_life = 32;
    client.handle(Input::Lobby(Box::new(update)));
    frame(&mut client);
    assert_eq!(client.handoff()["focus"], "starting life");
    choose(&mut client, "Save settings");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::Settings { settings: expected }]
    );
    assert_eq!(client.handoff()["focus"], "close");
    back(&mut client);
    assert_eq!(client.handoff()["focus"], "Game");
    assert!(reads(&frame(&mut client), "Waiting for guest…"));
}

#[test]
fn a_seat_change_drops_the_host_draft_and_a_guest_can_only_read_game_settings() {
    let mut update = two_seats();
    let mut client = connected(update.clone());
    choose(&mut client, "Game");
    paste(&mut client, "starting life", "32");
    let view = update.view.as_mut().unwrap();
    view.you.0 = 1;
    view.invite = None;
    client.handle(Input::Lobby(Box::new(update.clone())));
    frame(&mut client);
    choose(&mut client, "Ready");
    assert_eq!(changes(&mut client), [LobbyChange::Ready { ready: true }]);
    choose(&mut client, "Game");
    let shown = frame(&mut client);
    assert!(reads(&shown, "20"));
    assert!(!has(&shown, Role::Field, "starting life"));
    assert!(!has(&shown, Role::Button, "Save settings"));
    update.view.as_mut().unwrap().you.0 = 0;
    client.handle(Input::Lobby(Box::new(update)));
    frame(&mut client);
    choose(&mut client, "Game");
    choose(&mut client, "Save settings");
    assert!(changes(&mut client).is_empty());
}

#[test]
fn a_peer_update_cancels_a_held_assist_and_back_restores_the_opener() {
    let mut update = lobby(true);
    let mut client = connected(update.clone());
    choose(&mut client, "Assists");
    assert_eq!(client.handoff()["focus"], "Turn upkeep");
    key(&mut client, KeyCode::Enter, KeyPhase::Down);
    update.view.as_mut().unwrap().assists.clear();
    client.handle(Input::Lobby(Box::new(update)));
    key(&mut client, KeyCode::Enter, KeyPhase::Up);
    assert!(changes(&mut client).is_empty());
    assert_eq!(client.handoff()["focus"], "Turn upkeep");
    press(&mut client, Role::Toggle, "Turn upkeep");
    assert!(matches!(
        changes(&mut client).as_slice(),
        [LobbyChange::SetAssist { on: true, .. }]
    ));
    back(&mut client);
    assert_eq!(client.handoff()["focus"], "Assists");
}

#[test]
fn leaving_requires_confirmation_and_returns_to_multiplayer() {
    let mut client = connected(lobby(false));
    back(&mut client);
    assert_eq!(client.handoff()["focus"], "Cancel");
    back(&mut client);
    assert!(has(&frame(&mut client), Role::Button, "Start"));
    choose(&mut client, "Leave table");
    assert!(!commands(&mut client).contains(&SessionCommand::TableLeave));
    choose(&mut client, "Leave table");
    assert!(commands(&mut client).contains(&SessionCommand::TableLeave));
    assert!(has(&frame(&mut client), Role::Button, "Solo table"));
}

#[test]
fn a_manual_ai_table_can_choose_the_opponent_and_start_without_menu_surfaces_in_play() {
    let mut update = two_seats();
    let view = update.view.as_mut().unwrap();
    view.ai = true;
    view.invite = None;
    view.can_start = true;
    let mut client = connected(update.clone());
    choose(&mut client, "Choose opponent deck");
    assert_eq!(commands(&mut client), [SessionCommand::DeckList]);
    back(&mut client);
    choose(&mut client, "Start");
    assert_eq!(changes(&mut client), [LobbyChange::Start]);
    client.handle(table_update());
    client.handle(Input::Lobby(Box::new(LobbyUpdate {
        view: None,
        game: None,
    })));
    let play = frame(&mut client);
    assert!(has(&play, Role::Region, "table"));
    assert!(play.menu_faces.is_empty());
    client.handle(Input::Lobby(Box::new(update)));
    assert!(has(&frame(&mut client), Role::Button, "Start"));
}

// A story cannot open Settings with a controller while a host draft is
// unsaved or inspect the change sent to the peer after closing it.
#[test]
fn the_controller_opens_menu_settings_and_returns_to_the_unsaved_lobby_draft() {
    use kit_ui::input::{PadButton, PadEvent};

    let update = two_seats();
    let mut expected = update.view.as_ref().unwrap().settings;
    expected.starting_life = 32;
    let mut client = connected(update);
    choose(&mut client, "Game");
    paste(&mut client, "starting life", "32");
    frame(&mut client);
    assert_eq!(client.handoff()["focus"], "starting life");
    for event in [
        PadEvent::Down(PadButton::Start),
        PadEvent::Up(PadButton::Start),
    ] {
        client.handle(Input::Device(DeviceInput::Pad(event)));
    }
    let shown = frame(&mut client);
    assert!(has(&shown, Role::Region, "menu body"));
    assert_eq!(client.handoff()["focus"], "Auto Tap");
    back(&mut client);
    assert_eq!(client.handoff()["focus"], "starting life");
    assert!(changes(&mut client).is_empty());
    choose(&mut client, "Save settings");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::Settings { settings: expected }]
    );
}
