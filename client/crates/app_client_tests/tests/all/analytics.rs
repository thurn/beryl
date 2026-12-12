//! The Analytics prompt: asked before the opening hand of the first match the player starts, when
//! the host has somewhere to send telemetry, and never again once answered. Yes saves both
//! collection switches on, No saves both off.

use app_client::Client;
use app_client::Input;
use app_client::command::{Request, SessionCommand};
use app_client::settings::Settings;
use app_screens::screens::start;
use kit_frame::frame::{Frame, Role};
use kit_ui::element::Action;
use kit_ui::input::{Input as DeviceInput, Insets, PointerPhase, Size};
use vellum_messages::Msg;
use vellum_protocol::AgentView;

use super::flat_layer::{centre, client, find, pointer};
use super::screens_compact::opening_update;

/// The prompt's title and question, as the owner wrote them.
const TITLE: &str = "Analytics";
const BODY: &str = "Is it ok if we collect anonymized crash reports and gameplay logs in order to help \
                    with debugging? You can change this at any time in the Settings.";

/// What the player sees of the prompt in the latest frame: its title, its question and the
/// buttons it offers, or `None` when its title is not drawn.
fn shown(frame: &Frame) -> Option<(Vec<String>, Vec<String>)> {
    let named = |role: Role| -> Vec<String> {
        (frame.resolved.iter())
            .filter(|element| element.role == role)
            .map(|element| frame.name(element.name).to_owned())
            .collect()
    };
    let texts = named(Role::Text);
    texts
        .iter()
        .any(|text| text == TITLE)
        .then(|| (texts, named(Role::Button)))
}

fn hand_cards(frame: &Frame) -> usize {
    frame
        .resolved
        .iter()
        .filter(|element| element.role == Role::Card && element.place.label() == "hand.yours")
        .count()
}

fn mulligan_buttons(frame: &Frame) -> impl Iterator<Item = &str> {
    frame
        .resolved
        .iter()
        .filter(|element| element.role == Role::Button)
        .map(|element| frame.name(element.name))
        .filter(|name| matches!(*name, "Keep 7" | "Mulligan"))
}

fn assert_opening(frame: &Frame) {
    assert!(shown(frame).is_none(), "Analytics is closed");
    assert_eq!(hand_cards(frame), 7, "the opening hand is shown");
    let mut buttons: Vec<_> = mulligan_buttons(frame).collect();
    buttons.sort_unstable();
    assert_eq!(buttons, ["Keep 7", "Mulligan"]);
}

fn press(client: &mut Client, name: &str) {
    let frame = client.last_frame();
    let at = centre(frame, find(frame, Role::Button, name));
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
}

/// A client whose host has a telemetry destination and has saved `settings`, on the start
/// screen.
fn on_start(settings: Settings) -> Client {
    let mut client = client();
    client.handle(Input::Telemetry(true));
    with_agents(client, settings)
}

/// `client` given the saved `settings` and an agent to play, which shows the start screen.
fn with_agents(mut client: Client, settings: Settings) -> Client {
    client.handle(Input::Settings(settings));
    client.handle(Input::Agents(vec![AgentView {
        name: "random".to_owned(),
        title: Msg::literal("Random"),
        description: Msg::literal("Plays at random"),
    }]));
    client
}

/// Presses Start and gives the client the new game's first view, its opening decision.
fn start_match(client: &mut Client) {
    client.dispatch(&Action::new(start::Message::Start(None)));
    assert!(
        std::iter::from_fn(|| client.next_command())
            .any(|command| matches!(command, SessionCommand::Start(_))),
        "Start sends the start command"
    );
    client.handle(Input::Update(Box::new(opening_update())));
}

/// Every settings save the client asked for since the last call.
fn saved(client: &mut Client) -> Vec<Settings> {
    std::iter::from_fn(|| client.next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings),
            _ => None,
        })
        .collect()
}

// The interface stories check the open panel's layout. Drive the client to check what appears
// after each answer and what a new client shows with the saved settings.
#[test]
fn analytics_precedes_the_opening_hand_and_saves_either_answer() {
    for (width, height) in [(1440.0, 900.0), (393.0, 759.0)] {
        let surface = DeviceInput::Surface {
            size: Size { width, height },
            scale: 2.0,
            safe_area: Insets::default(),
        };
        for (answer, collect) in [("Yes", true), ("No", false)] {
            let mut client = on_start(Settings::default());
            client.handle(Input::Device(surface.clone()));
            start_match(&mut client);
            for now in [1, 16_000_000, 500_000_000] {
                let frame = client.frame(now);
                assert_eq!(hand_cards(frame), 0, "the hand waits for Analytics");
                assert!(mulligan_buttons(frame).next().is_none());
            }
            let (texts, buttons) = shown(client.last_frame()).expect("Analytics opens");
            assert!(texts.iter().any(|text| text == BODY), "{texts:?}");
            assert!(buttons.contains(&"Yes".to_owned()), "{buttons:?}");
            assert!(buttons.contains(&"No".to_owned()), "{buttons:?}");

            saved(&mut client);
            press(&mut client, answer);
            let mut saves = saved(&mut client);
            let settings = saves.pop().expect("the answer saves the settings");
            assert!(settings.analytics_answered);
            assert_eq!(settings.collect_crash_reports, collect);
            assert_eq!(settings.collect_gameplay_logs, collect);
            assert_eq!(client.next_command(), None, "the hand is still undecided");
            client.frame(516_000_000);
            assert_opening(client.frame(1_000_000_000));

            let mut restarted = on_start(settings);
            restarted.handle(Input::Device(surface.clone()));
            start_match(&mut restarted);
            assert!(shown(restarted.frame(1)).is_none());
            restarted.frame(16_000_000);
            assert_opening(restarted.frame(500_000_000));
        }
    }
}

#[test]
fn a_game_resumed_at_launch_is_not_asked_about() {
    let mut client = on_start(Settings::default());
    // The session resumes the newest game: its views arrive with no Start pressed.
    client.handle(Input::Update(Box::new(opening_update())));
    assert!(shown(client.frame(1)).is_none());
}

#[test]
fn a_build_with_no_destination_never_asks() {
    let mut client = with_agents(client(), Settings::default());
    start_match(&mut client);
    assert!(shown(client.frame(1)).is_none());
}

// A story cannot see duplicate persistence requests or the next hand.
#[test]
fn the_menu_waits_for_an_explicit_answer_before_showing_the_hand() {
    use app_screens::screens::analytics::Message;
    use kit_ui::input::{Nav, NavEvent, NavPhase};

    for (collect, fair) in [(true, true), (false, false)] {
        let mut client = on_start(Settings::default());
        client.dispatch(&Action::new(start::Message::Menu(
            start::menu::MenuAction::Preview,
        )));
        if !fair {
            client.dispatch(&Action::new(start::Message::FairDeal));
        }
        start_match(&mut client);
        client.frame(1);
        client.frame(500_000_000);
        assert!(shown(client.last_frame()).is_some());
        assert_eq!(hand_cards(client.last_frame()), 0);
        let frame = client.last_frame();
        assert!(!frame.menu_faces.is_empty());
        assert!(
            frame
                .resolved
                .iter()
                .all(|item| item.role != Role::Player && frame.name(item.name) != "corner")
        );
        assert_eq!(client.handoff()["focus"], "No");
        saved(&mut client);
        let nav = |client: &mut Client, action| {
            for phase in [NavPhase::Down, NavPhase::Up] {
                client.handle(Input::Device(DeviceInput::Nav(NavEvent { action, phase })));
            }
        };
        nav(&mut client, Nav::Cancel);
        assert!(saved(&mut client).is_empty());
        assert!(shown(client.frame(550_000_000)).is_some());
        if collect {
            nav(&mut client, Nav::Down);
        }
        nav(&mut client, Nav::Confirm);
        client.dispatch(&Action::new(Message::Answer(!collect)));
        let saves = saved(&mut client);
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].collect_crash_reports, collect);
        assert_eq!(saves[0].collect_gameplay_logs, collect);
        assert!(saves[0].analytics_answered);
        client.frame(600_000_000);
        assert_opening(client.frame(1_100_000_000));
    }
}
