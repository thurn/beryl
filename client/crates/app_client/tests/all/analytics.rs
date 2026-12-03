//! The Analytics prompt: asked over the opening hand of the first match the player starts, when
//! the host has somewhere to send telemetry, and never again once answered. Yes saves both
//! collection switches on, No saves both off.

use app_client::Client;
use app_client::Input;
use app_client::command::{Request, SessionCommand};
use app_client::settings::Settings;
use app_screens::screens::analytics::{BODY, TITLE};
use app_screens::screens::start;
use beryl_messages::Msg;
use beryl_protocol::AgentView;
use kit_frame::frame::Role;
use kit_ui::element::Action;
use kit_ui::input::PointerPhase;

use super::flat_layer::{centre, client, deciding, find, pointer, prompt};

/// What the player sees of the prompt in the latest frame: its title, its question and the
/// buttons it offers, or `None` when its title is not drawn.
fn shown(client: &mut Client) -> Option<(Vec<String>, Vec<String>)> {
    let frame = client.frame(1);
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

fn press(client: &mut Client, name: &str) {
    let frame = client.frame(1);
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
    client.handle(deciding(prompt("Pay {1}{U}")));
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

#[test]
fn the_first_match_asks_over_its_opening_decision_with_the_owners_words() {
    let mut client = on_start(Settings::default());
    start_match(&mut client);
    let (texts, buttons) = shown(&mut client).expect("the prompt opens");
    assert!(texts.iter().any(|text| text == BODY), "{texts:?}");
    assert_eq!(
        BODY,
        "Is it ok if we collect anonymized crash reports and gameplay logs in order to help \
         with debugging? You can change this at any time in the Settings."
    );
    assert_eq!(TITLE, "Analytics");
    assert!(buttons.contains(&"Yes".to_owned()), "{buttons:?}");
    assert!(buttons.contains(&"No".to_owned()), "{buttons:?}");
    // The game's own prompt waits under it: its button takes no press.
    press(&mut client, "Auto Pay");
    assert_eq!(client.next_command(), None, "the prompt takes the press");
    assert!(
        shown(&mut client).is_some(),
        "the prompt stays open until answered"
    );
}

#[test]
fn no_saves_both_switches_off_and_closes_the_prompt() {
    let mut client = on_start(Settings::default());
    start_match(&mut client);
    saved(&mut client);
    press(&mut client, "No");
    let saves = saved(&mut client);
    let last = saves.last().expect("No saves the settings");
    assert!(last.analytics_answered);
    assert!(!last.collect_crash_reports);
    assert!(!last.collect_gameplay_logs);
    assert!(shown(&mut client).is_none(), "the prompt closes");
}

#[test]
fn yes_saves_both_switches_on_and_a_later_start_never_asks_again() {
    let mut client = on_start(Settings::default());
    start_match(&mut client);
    saved(&mut client);
    press(&mut client, "Yes");
    let saves = saved(&mut client);
    let last = saves.last().expect("Yes saves the settings").clone();
    assert!(last.analytics_answered);
    assert!(last.collect_crash_reports);
    assert!(last.collect_gameplay_logs);
    assert!(shown(&mut client).is_none(), "the prompt closes");

    // The app starts again with what was saved.
    let mut restarted = on_start(last);
    start_match(&mut restarted);
    assert!(
        shown(&mut restarted).is_none(),
        "an answered prompt is not asked again"
    );
}

#[test]
fn a_game_resumed_at_launch_is_not_asked_about() {
    let mut client = on_start(Settings::default());
    // The session resumes the newest game: its views arrive with no Start pressed.
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert!(shown(&mut client).is_none());
}

#[test]
fn a_build_with_no_destination_never_asks() {
    let mut client = with_agents(client(), Settings::default());
    start_match(&mut client);
    assert!(shown(&mut client).is_none());
}
