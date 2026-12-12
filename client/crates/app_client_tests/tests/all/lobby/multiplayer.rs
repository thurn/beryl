//! Story checks cannot inspect session commands or vary when the replies
//! arrive relative to a second visit. Drive those through the real client.

use super::{
    Client, Input, Reply, Role, SessionCommand, client_at_launch, commands, frame, has, paste,
    press, reads,
};
use app_screens::screens::start::{Message, menu::MenuAction};
use kit_ui::element::Action;
use kit_ui::input::{Input as Device, Key, KeyCode, KeyPhase, Modifiers};
use vellum_messages::Msg;
use vellum_protocol::ipc::{LobbyChange, SavedTable, TableLink};

fn home() -> Client {
    let mut client = client_at_launch();
    client.dispatch(&Action::new(Message::Menu(MenuAction::Preview)));
    client.handle(Input::Agents(Vec::new()));
    assert!(has(&frame(&mut client), Role::Button, "Multiplayer"));
    assert!(!commands(&mut client).contains(&SessionCommand::TableSaved));
    client
}

fn choose(client: &mut Client, label: &str) {
    press(client, Role::Button, label);
    frame(client);
}

fn host_key(client: &mut Client) {
    for phase in [KeyPhase::Down, KeyPhase::Repeat, KeyPhase::Up] {
        client.handle(Input::Device(Device::Key(Key {
            code: KeyCode::N,
            phase,
            modifiers: Modifiers {
                command: true,
                ..Modifiers::default()
            },
        })));
    }
    frame(client);
}

#[test]
fn only_multiplayer_reads_saves_and_the_previous_reply_cannot_replace_the_new_list() {
    let mut client = home();
    choose(&mut client, "Multiplayer");
    assert_eq!(commands(&mut client), [SessionCommand::TableSaved]);
    choose(&mut client, "close");
    choose(&mut client, "Multiplayer");
    assert_eq!(commands(&mut client), [SessionCommand::TableSaved]);
    client.handle(Input::Reply(Reply::TableSaved(Err(Msg::literal("stale")))));
    assert!(!reads(&frame(&mut client), "stale"));
    let saved = |id: &str, host: &str, unreadable| SavedTable {
        id: id.into(),
        host: host.into(),
        guest: None,
        unreadable,
    };
    client.handle(Input::Reply(Reply::TableSaved(Ok(vec![
        saved("bad", "Sam", Some(Msg::literal("Damaged save"))),
        saved("right", "Alex", None),
    ]))));
    assert!(reads(&frame(&mut client), "Damaged save"));
    choose(&mut client, "Resume table");
    assert_eq!(
        commands(&mut client),
        [SessionCommand::TableResume("right".into())]
    );
}

#[test]
fn host_key_only_opens_from_multiplayer_and_local_only_reaches_the_session() {
    let mut client = home();
    host_key(&mut client);
    choose(&mut client, "Multiplayer");
    host_key(&mut client);
    paste(&mut client, "table name", " Sam ");
    press(&mut client, Role::Toggle, "Local only");
    choose(&mut client, "Host");
    assert_eq!(
        commands(&mut client),
        [
            SessionCommand::TableSaved,
            SessionCommand::TableHost {
                name: "Sam".into(),
                link: TableLink::Local,
            }
        ]
    );
}

#[test]
fn a_refused_join_preserves_the_pasted_invite_and_name_for_retry() {
    let mut client = home();
    choose(&mut client, "Multiplayer");
    choose(&mut client, "Join a table");
    paste(&mut client, "table name", "Alex");
    paste(&mut client, "invite code", " 123456 ");
    let join = SessionCommand::TableJoin {
        invite: "123456".into(),
        name: "Alex".into(),
    };
    choose(&mut client, "Join");
    assert_eq!(
        commands(&mut client),
        [SessionCommand::TableSaved, join.clone()]
    );
    client.handle(Input::Reply(Reply::TableOpen(Err(Msg::literal(
        "Expired invite",
    )))));
    assert!(reads(&frame(&mut client), "Expired invite"));
    choose(&mut client, "Join");
    assert_eq!(commands(&mut client), [join]);
}

#[test]
fn manual_ai_and_solo_request_a_table() {
    for (label, change) in [
        ("Solo table", LobbyChange::Solo),
        ("Play against AI", LobbyChange::Ai),
    ] {
        let mut client = home();
        choose(&mut client, "Multiplayer");
        choose(&mut client, label);
        assert_eq!(
            commands(&mut client),
            [
                SessionCommand::TableSaved,
                SessionCommand::TableLobby(change)
            ]
        );
    }
}

#[test]
fn a_compact_window_can_join_or_play_solo_but_cannot_host() {
    use kit_ui::input::{Insets, Size};

    let mut client = home();
    client.handle(Input::Device(Device::Surface {
        size: Size {
            width: 393.0,
            height: 780.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    frame(&mut client);
    choose(&mut client, "Multiplayer");
    host_key(&mut client);
    let page = frame(&mut client);
    assert!(!has(&page, Role::Button, "Host a table"));
    assert!(!has(&page, Role::Field, "table name"));
    choose(&mut client, "Join a table");
    assert!(has(&frame(&mut client), Role::Field, "invite code"));
    choose(&mut client, "Cancel");
    choose(&mut client, "Solo table");
    assert_eq!(
        commands(&mut client),
        [
            SessionCommand::TableSaved,
            SessionCommand::TableLobby(LobbyChange::Solo)
        ]
    );
}
