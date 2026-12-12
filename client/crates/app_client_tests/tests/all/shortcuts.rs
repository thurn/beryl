//! Declared keyboard shortcuts: every shortcut the web interface answers is declared by a
//! registered feature, and none is matched by the client itself.

use app_client::Client;
use app_client::Input;
use app_client::settings::Settings;
use app_screens::screens::Screen;
use game_manual::features::table;
use game_manual::manual::bindings::Bindings;
use game_manual::manual::commands::{COMMANDS, Scope};
use game_table::words::key_part;
use kit_scene::rebinds::{Device, Rebinds};
use kit_scene::{Keys, Reach};
use kit_ui::element::Chord;
use kit_ui::input::{Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers};
use vellum_messages::Msg;
use vellum_protocol::AgentView;

/// Whether a registered feature declares the keys of the input row `id`.
fn declares_action(id: &'static str) -> bool {
    (Client::shortcuts().iter()).any(|shortcut| shortcut.keys == Keys::Action(id))
}

/// Whether a registered feature declares the keys of the command `id`.
fn declares_command(id: &'static str) -> bool {
    (Client::shortcuts().iter()).any(|shortcut| shortcut.keys == Keys::Command(id))
}

#[test]
fn every_shortcut_of_the_web_interface_is_declared_by_a_feature() {
    // The game's keys: the bug report (`ui/src/components/bugReportKeys.ts`), undo and Escape
    // (`ui/src/stage/StageBoard.tsx`), and Enter on the start screen
    // (`ui/src/screens/StartScreen.tsx`).
    for id in [
        "bug_report",
        "save_report",
        "undo",
        "primary",
        "confirm",
        "cancel",
    ] {
        assert!(declares_action(id), "{id} is declared");
    }
    for id in ["start_play", "start_gallery", "start_testing", "start_back"] {
        assert!(declares_action(id), "{id} is declared");
    }
    for id in ["dock_next", "dock_previous", "dock_restart", "settings"] {
        assert!(declares_action(id), "{id} is declared");
    }
    // The lobby's keys (`ui/src/screens/Lobby.tsx`) and the start screen's host key
    // (`ui/src/table/lobby/TableEntries.tsx`), which `ui/src/table/shortcuts.ts` resolves from
    // `data/table-commands.json`.
    for id in [
        "lobby.paste_deck",
        "lobby.change_deck",
        "lobby.unload_deck",
        "lobby.sideboard",
        "lobby.ready",
        "table.leave",
        "lobby.host",
    ] {
        assert!(declares_command(id), "{id} is declared");
    }
    // Every table command's own keys (`ui/src/table/keyboard.ts`): the table declares the
    // whole group, and its own keys send that command.
    assert!((Client::shortcuts().iter()).any(|shortcut| shortcut.keys == Keys::Commands("table")));
    let bindings = Bindings::new();
    for (index, command) in COMMANDS.iter().enumerate() {
        if command.scope != Scope::Table {
            continue;
        }
        for key in command.key.iter().chain(command.key_aliases) {
            let chord = Chord::parse(key.mac, true).expect("a readable binding");
            let sent = table::shortcut(&bindings, chord, true);
            assert_eq!(
                sent,
                Some(table::Message::Shortcut(
                    u16::try_from(index).unwrap(),
                    false
                )),
                "{} sends {}",
                key.mac,
                command.id
            );
        }
    }
}

#[test]
fn the_bug_report_and_undo_answer_on_every_screen() {
    let reach = |id: &'static str| {
        (Client::shortcuts().iter())
            .find(|shortcut| shortcut.keys == Keys::Action(id))
            .map(|shortcut| shortcut.reach)
    };
    assert_eq!(reach("bug_report"), Some(Reach::App));
    assert_eq!(reach("undo"), Some(Reach::App));
    assert_eq!(reach("settings"), Some(Reach::App));
    assert_eq!(reach("start_play"), Some(Reach::Shown));
}

/// The keys each declared row had when they were written into the source, which the table
/// keeps as defaults.
const OLD_DEFAULTS: [(&str, &[&str]); 14] = [
    (
        "bug_report",
        &["Cmd+B", "Ctrl+B", "Cmd+Shift+B", "Ctrl+Shift+B"],
    ),
    ("save_report", &["Cmd+Return"]),
    ("undo", &["Cmd+Z"]),
    ("primary", &["Space"]),
    ("confirm", &["Return"]),
    ("cancel", &["Escape"]),
    ("start_play", &["Return"]),
    ("start_gallery", &["G"]),
    ("start_testing", &["T"]),
    ("start_back", &["Escape"]),
    ("dock_next", &["]"]),
    ("dock_previous", &["["]),
    ("dock_restart", &["R"]),
    ("settings", &[]),
];

#[test]
fn every_declared_row_keeps_the_key_it_had() {
    let data = crate::test_data::data();
    let rebinds = Rebinds::new(&data.input.actions);
    for (id, old) in OLD_DEFAULTS {
        let keys: Vec<&str> = rebinds.keys(id).collect();
        assert_eq!(keys, old, "{id}");
    }
    assert_eq!(
        rebinds.binding("undo", Device::Controller),
        Some("left_trigger")
    );
    assert_eq!(
        rebinds.binding("settings", Device::Controller),
        Some("start")
    );
}

fn press(client: &mut Client, code: KeyCode, modifiers: Modifiers) {
    for phase in [KeyPhase::Down, KeyPhase::Up] {
        client.handle(Input::Device(DeviceInput::Key(Key {
            code,
            phase,
            modifiers,
        })));
    }
}

/// A client on the start screen whose player has bound `id` to `key`, if given.
fn on_start(rebound: Option<(&str, &str)>) -> Client {
    let mut client = super::flat_layer::client();
    let mut settings = Settings::default();
    if let Some((id, key)) = rebound {
        settings
            .input
            .keyboard
            .insert(id.to_owned(), Some(key.to_owned()));
    }
    client.handle(Input::Settings(settings));
    // An agent to play makes the start screen the one shown.
    client.handle(Input::Agents(vec![AgentView {
        name: "random".to_owned(),
        title: Msg::literal("Random"),
        description: Msg::literal("Plays at random"),
    }]));
    client
}

fn tools(client: &mut Client) {
    use app_screens::screens::start::{
        Message,
        menu::{MenuAction, Page},
    };
    use kit_ui::element::Action;

    for page in [Page::About, Page::DeveloperTools] {
        client.dispatch(&Action::new(Message::Menu(MenuAction::Visit(page))));
        client.frame(1);
    }
}

#[test]
fn a_rebound_start_key_answers_and_the_old_key_does_not() {
    let mut client = on_start(None);
    assert_eq!(client.screen(), Screen::Start);
    tools(&mut client);
    press(&mut client, KeyCode::G, Modifiers::default());
    assert_eq!(client.screen(), Screen::Gallery, "G is the default");

    let mut client = on_start(Some(("start_gallery", "H")));
    tools(&mut client);
    press(&mut client, KeyCode::G, Modifiers::default());
    assert_eq!(
        client.screen(),
        Screen::Start,
        "the old key no longer answers"
    );
    press(&mut client, KeyCode::H, Modifiers::default());
    assert_eq!(client.screen(), Screen::Gallery, "the new key answers");
}

#[test]
fn a_key_bound_to_settings_opens_the_settings_sheet() {
    let opened = |client: &mut Client| {
        let frame = client.frame(1);
        (frame.resolved.iter()).any(|element| frame.name(element.name) == "Gameplay")
    };
    let mut client = on_start(None);
    press(&mut client, KeyCode::S, Modifiers::default());
    assert!(
        !opened(&mut client),
        "Settings has no key until one is bound"
    );
    let mut client = on_start(Some(("settings", "S")));
    press(&mut client, KeyCode::S, Modifiers::default());
    assert!(opened(&mut client));
}

#[test]
fn a_menu_row_shows_the_key_the_player_bound() {
    let data = crate::test_data::data();
    let undo = (Client::shortcuts().iter())
        .find(|shortcut| shortcut.keys == Keys::Action("undo"))
        .expect("undo is declared");
    let words = game_table::words::english();
    let describe = |rebinds: &Rebinds<'_>, mac: bool| {
        undo.describe(rebinds, mac, &|part| key_part(&words, mac, part))
    };
    let defaults = Rebinds::new(&data.input.actions);
    assert_eq!(describe(&defaults, true), "Cmd+Z");
    assert_eq!(describe(&defaults, false), "Ctrl+Z");
    let mut rebound = Rebinds::new(&data.input.actions);
    rebound.bind("undo", Device::Keyboard, "Cmd+Y", true);
    assert_eq!(describe(&rebound, true), "Cmd+Y");
    assert_eq!(describe(&rebound, false), "Ctrl+Y");
}

#[test]
fn declared_shortcuts_are_labelled_as_they_were_before_they_were_messages() {
    let words = game_table::words::english();
    let labels: Vec<String> = Client::shortcuts()
        .iter()
        .map(|shortcut| shortcut.label.text(|id| game_table::words::say(&words, id)))
        .collect();
    for old in [
        "Report bug",
        "Save report",
        "Undo",
        "Press the orange button",
        "Clear selection",
        "Table command",
        "Change deck",
        "Paste decklist",
        "Unload deck",
        "Sideboard",
        "Ready",
        "Leave table",
        "Play",
        "Gallery",
        "Testing",
        "Host a table",
        "Back",
        "Next example",
        "Previous example",
        "Restart example",
    ] {
        assert!(labels.iter().any(|label| label == old), "{old}");
    }
}

#[test]
fn nav_context_covers_start_gallery_testing_and_playground_dock() {
    use app_client::command::Reply;
    use app_screens::screens::testing::playground::{Card, Example};
    use app_screens::screens::{start, testing, tools::Tool};
    use kit_frame::frame::Role;
    use kit_ui::element::Action;
    use kit_ui::input::PointerPhase;
    use vellum_protocol::testing::ViewBuilder;
    use vellum_protocol::{GameUpdate, SessionId};

    let mut client = on_start(None);
    client.handle(Input::Recordings(vec!["demo".to_owned()]));
    assert_eq!(client.screen(), Screen::Start);
    assert_eq!(client.nav_context(), "global");
    tools(&mut client);

    // The menu owns navigation until the example opens the game.
    press(&mut client, KeyCode::G, Modifiers::default());
    assert_eq!(client.screen(), Screen::Gallery);
    assert_eq!(client.nav_context(), "global");

    // Back returns to Start, and T opens Testing.
    press(&mut client, KeyCode::Escape, Modifiers::default());
    assert_eq!(client.screen(), Screen::Start);
    press(&mut client, KeyCode::T, Modifiers::default());
    assert_eq!(client.screen(), Screen::Testing);
    assert_eq!(client.nav_context(), "global");
    client.dispatch(&Action::new(start::Message::Menu(Tool::Playground.visit())));
    client.handle(Input::Reply(Reply::PlaygroundFound(
        String::new(),
        Some("Counterspell".to_owned()),
    )));
    client.dispatch(&Action::new(testing::Message::Pick));

    // Playing an example opens the playground dock over Screen::Game, which stays in the
    // testing context while the dock is active for that session.
    client.handle(Input::Reply(Reply::PlaygroundExamples(Ok(Card {
        name: "Counterspell".to_owned(),
        slug: "counterspell".to_owned(),
        examples: vec![Example {
            title: "Cast".to_owned(),
            label: "Cast".to_owned(),
            name: "cast".to_owned(),
        }],
        missing: Vec::new(),
    }))));
    let frame = client.frame(1);
    let index = super::flat_layer::find(frame, Role::Button, "Cast");
    let at = super::flat_layer::centre(frame, index);
    client.handle(super::flat_layer::pointer(PointerPhase::Down, at));
    client.handle(super::flat_layer::pointer(PointerPhase::Up, at));
    let session = SessionId(7);
    client.handle(Input::Reply(Reply::PlaygroundStarted(Ok(session))));
    client.handle(Input::Update(Box::new(GameUpdate {
        session,
        view: ViewBuilder::sample().build(),
    })));
    assert_eq!(client.screen(), Screen::Game);
    assert_eq!(client.nav_context(), "testing");

    // Without the dock for the current session, Screen::Game uses the game context.
    client.handle(Input::Update(Box::new(GameUpdate {
        session: SessionId(8),
        view: ViewBuilder::sample().build(),
    })));
    assert_eq!(client.nav_context(), "game");

    // Opening a sheet switches to the sheet context.
    let mut settings_client = on_start(Some(("settings", "S")));
    press(&mut settings_client, KeyCode::S, Modifiers::default());
    assert_eq!(settings_client.nav_context(), "sheet");
}
