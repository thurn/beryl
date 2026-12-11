use super::*;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use vellum_protocol::ipc::{LobbyChange, LobbyView, TableLink};

fn profile(path: &Path) -> (Live, Receiver<Input>) {
    let (send, receive) = channel();
    let dirs = Dirs {
        data: path.to_owned(),
        logs: path.join("logs"),
        bugs: path.join("bugs"),
    };
    (Live::new(Some(dirs), Inbox::new(send, || true)), receive)
}

fn joined_lobby(inbox: &Receiver<Input>) -> LobbyView {
    loop {
        match inbox
            .recv_timeout(Duration::from_secs(10))
            .expect("both seats receive the lobby after joining")
        {
            Input::Lobby(update) => {
                if let Some(view) = update.view
                    && view.seats.iter().all(|seat| seat.name.is_some())
                {
                    return view;
                }
            }
            Input::TableError(reason) => panic!("{}", MsgText(&reason)),
            _ => {}
        }
    }
}

#[test]
fn the_native_host_and_guest_commands_open_the_same_iroh_table() {
    let profiles = tempfile::tempdir().unwrap();
    let (mut host, host_inbox) = profile(&profiles.path().join("host"));
    let (mut guest, guest_inbox) = profile(&profiles.path().join("guest"));
    host.tables = host.tables.with_iroh_loopback();

    let reply = host.run(SessionCommand::TableHost {
        link: TableLink::Iroh,
        name: "Host".into(),
    });
    assert_eq!(reply, Reply::TableOpen(Ok(())));
    let Reply::TableLobby(Ok(Some(lobby))) =
        host.run(SessionCommand::TableLobby(LobbyChange::View))
    else {
        panic!("hosting opens the lobby");
    };
    let invite = lobby.view.unwrap().invite.unwrap();
    assert!(invite.starts_with("vellum:"));

    let reply = guest.run(SessionCommand::TableJoin {
        invite,
        name: "Guest".into(),
    });
    assert_eq!(reply, Reply::TableOpen(Ok(())));
    let host_view = joined_lobby(&host_inbox);
    let guest_view = joined_lobby(&guest_inbox);
    assert_ne!(host_view.you, guest_view.you);
    for view in [&host_view, &guest_view] {
        let names: Vec<_> = view.seats.iter().map(|seat| seat.name.as_deref()).collect();
        assert_eq!(names, [Some("Host"), Some("Guest")]);
    }
    guest.end();
    host.end();
}

/// A game whose decklists hold no dungeon still gets the record of the Goblin that Lost Mine of
/// Phandelver's Goblin Lair makes, which the player saw drawn as a card back.
#[test]
fn decklist_records_include_the_tokens_dungeon_rooms_make() {
    let records = decklist_records(&[vec![(1, "Island".to_owned())]]);
    let goblin = vellum_card_store::STORE
        .card("Lost Mine of Phandelver")
        .and_then(|record| record.tokens.into_iter().find(|link| link.name == "Goblin Token"))
        .expect("the store links the dungeon's Goblin");
    let key = vellum_session::card_records::token_printing_key(&goblin.name, &goblin.scryfall_id);
    assert!(records.tokens.contains_key(&key), "no record for {key}");
}
