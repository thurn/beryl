//! Frame checks cannot observe the seat a deck was sent to, the submitted
//! text after an error or the orders of replies to different library reads.

use super::super::{DeckImportRequest, Reply, SessionError, imported, saved};
use super::{
    DeviceInput, Input, KeyCode, KeyPhase, LobbyChange, Role, SessionCommand, back, changes,
    choose, commands, connected, frame, has, key, lobby, paste, reads, two_seats,
};
use kit_ui::input::{Insets, Size};
use vellum_messages::Msg;

#[test]
fn reviewing_the_other_seats_deck_does_not_load_it_into_the_players_seat() {
    let mut update = two_seats();
    let view = update.view.as_mut().unwrap();
    view.ai = true;
    view.invite = None;
    let mut client = connected(update);
    choose(&mut client, "Change");
    back(&mut client);
    choose(&mut client, "Choose opponent deck");
    assert_eq!(
        commands(&mut client),
        [SessionCommand::DeckList, SessionCommand::DeckList]
    );
    client.handle(Input::Reply(Reply::DeckList(Ok(vec![saved("Outdated")]))));
    assert!(!has(&frame(&mut client), Role::Button, "Outdated"));
    client.handle(Input::Reply(Reply::DeckList(Ok(vec![
        saved("Mine"),
        saved("Opponent"),
    ]))));
    frame(&mut client);
    choose(&mut client, "Opponent");
    assert!(reads(&frame(&mut client), "36 × Island"));
    assert!(changes(&mut client).is_empty());
    back(&mut client);
    assert_eq!(client.handoff()["focus"], "Opponent");
    choose(&mut client, "Opponent");
    choose(&mut client, "Load deck");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::AiDeck {
            name: "Opponent".into()
        }]
    );
    assert_eq!(client.handoff()["focus"], "Choose opponent deck");
    choose(&mut client, "Change");
    client.handle(Input::Reply(Reply::DeckList(Ok(vec![saved("Mine")]))));
    frame(&mut client);
    choose(&mut client, "Mine");
    choose(&mut client, "Load deck");
    let deck = imported("Mine");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::LoadDeck {
            main: deck.main,
            side: deck.side
        }]
    );
    assert_eq!(client.handoff()["focus"], "Change");
    choose(&mut client, "Unload deck");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::LoadDeck {
            main: Vec::new(),
            side: Vec::new()
        }]
    );
}

#[test]
fn a_long_list_can_be_corrected_above_the_keyboard_and_resubmitted() {
    let mut client = connected(lobby(false));
    choose(&mut client, "Change");
    client.handle(Input::Reply(Reply::DeckList(Ok(vec![]))));
    frame(&mut client);
    choose(&mut client, "Paste decklist");
    paste(&mut client, "deck name", "Islands");
    let lines = "1 Island\n".repeat(35);
    paste(&mut client, "decklist", &format!("{lines}1 Islands"));
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 393.0,
            height: 370.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    let shown = frame(&mut client);
    let field = shown
        .resolved
        .iter()
        .find(|item| item.role == Role::Field && shown.name(item.name) == "decklist")
        .unwrap();
    let clip = field.clip.expect("the page clips the list");
    let bottom = field
        .corners
        .iter()
        .map(|corner| corner.y)
        .fold(0.0_f32, f32::max);
    assert!(
        bottom <= clip.y + clip.height + 20.0,
        "the edited last line is visible"
    );
    assert_eq!(client.handoff()["focus"], "decklist");
    for code in [KeyCode::Backspace, KeyCode::Enter] {
        for phase in [KeyPhase::Down, KeyPhase::Up] {
            key(&mut client, code, phase);
        }
    }
    client.handle(Input::Device(DeviceInput::Paste("4 Counterspell".into())));
    let corrected = format!("{lines}1 Island\n4 Counterspell");
    assert_eq!(client.field("decklist").text, corrected);
    commands(&mut client);
    choose(&mut client, "Import");
    let request = SessionCommand::DeckImport(DeckImportRequest {
        name: "Islands".into(),
        text: Some(corrected.clone()),
        cod: None,
    });
    assert_eq!(
        commands(&mut client).as_slice(),
        std::slice::from_ref(&request)
    );
    client.handle(Input::Reply(Reply::DeckImport(Err(SessionError::Io {
        reason: Msg::literal("The library is busy."),
    }))));
    assert!(reads(&frame(&mut client), "The library is busy."));
    back(&mut client);
    assert_eq!(client.field("decklist").text, corrected);
    choose(&mut client, "Import");
    assert_eq!(commands(&mut client), [request]);
    client.handle(Input::Reply(Reply::DeckImport(Ok(imported("Islands")))));
    frame(&mut client);
    assert_eq!(client.field("decklist").text, "");
    assert_eq!(client.handoff()["focus"], "Change");
}

#[test]
fn sideboarding_uses_the_current_card_name_and_the_session_counts() {
    let mut update = lobby(true);
    let view = update.view.as_mut().unwrap();
    let deck = imported("Control");
    view.main = deck.main;
    view.side = deck.side;
    let mut client = connected(update.clone());
    choose(&mut client, "Sideboard");
    choose(&mut client, "Move Counterspell to sideboard");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::Sideboard {
            into_main: Vec::new(),
            into_side: vec![("Counterspell".into(), 1)],
        }]
    );
    let view = update.view.as_mut().unwrap();
    view.main[1].1 = 3;
    view.side.insert(0, ("Counterspell".into(), 1));
    view.seats[0].main_count = 39;
    view.seats[0].side_count = 9;
    client.handle(Input::Lobby(Box::new(update)));
    assert!(reads(&frame(&mut client), "39 main · 9 sideboard"));
    choose(&mut client, "Move Negate to main deck");
    assert_eq!(
        changes(&mut client),
        [LobbyChange::Sideboard {
            into_main: vec![("Negate".into(), 1)],
            into_side: Vec::new(),
        }]
    );
    choose(&mut client, "Done");
    assert_eq!(client.handoff()["focus"], "Sideboard");
}
