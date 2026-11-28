//! Space presses the prompt's primary (orange) button in every prompt, as it does in Arena, not
//! only at a priority. Each prompt state that the embedded prompt stories hold is given to a
//! fresh client: Space must send the same command as a click on the enabled primary button,
//! nothing when that button is disabled or absent, and nothing while a text field has the focus,
//! where Space types a space instead.

use app_client::Input;
use app_client::command::SessionCommand;
use app_client::driver::Recording;
use beryl_protocol::GameUpdate;
use beryl_protocol::ipc::FixtureMessage;
use beryl_protocol::prompt::{ClickReply, ClickRequest};
use beryl_protocol::protocol::Status;
use game_probe::story::{Body, Story};
use kit_frame::frame::{Role, StateBits};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers, PointerPhase, TextChange};
use serde::Deserialize;

use super::flat_layer::{centre, client, pointer};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// Every prompt state of the embedded stories kept under `game_hud/stories/prompts/`, named by
/// its story: each view that asks the viewer to decide, and each recorded click reply that
/// changes the prompt, such as a pick that lights "Submit 1", put in place of the prompt of the
/// view it answered.
fn prompt_states() -> Vec<(String, GameUpdate)> {
    let mut states = Vec::new();
    let catalog = app_client::stories::embedded();
    let prompt_stories = (catalog.iter()).filter(|source| {
        source.name.starts_with("story/game_hud/") && source.feature.as_deref() == Some("prompts")
    });
    for source in prompt_stories {
        let Body::Capture { capture, .. } = Story::parse(&source.text).unwrap().body else {
            continue;
        };
        let views = Recording(capture.messages.clone()).views().unwrap();
        let deciding = |update: &GameUpdate| matches!(update.view.status, Status::Deciding { .. });
        for view in views.iter().filter(|update| deciding(update)) {
            states.push((source.name.to_string(), view.clone()));
        }
        for message in &capture.messages {
            let FixtureMessage::Response {
                command,
                request: Some(request),
                value,
            } = message
            else {
                continue;
            };
            if command != "click" {
                continue;
            }
            let request = ClickRequest::deserialize(request).unwrap();
            let ClickReply::Open { prompt } = ClickReply::deserialize(value).unwrap() else {
                continue;
            };
            let answered = views.iter().rev().find(|update| {
                matches!(&update.view.status,
                    Status::Deciding { decision } if decision.id == request.decision)
            });
            let mut update = answered
                .expect("a click reply answers a recorded view")
                .clone();
            let Status::Deciding { decision } = &mut update.view.status else {
                unreachable!("the view is deciding");
            };
            decision.prompt = prompt;
            states.push((format!("{} after {:?}", source.name, request.click), update));
        }
    }
    states
}

/// A client showing `update` with its animations finished, and nothing sent yet.
fn settled(update: &GameUpdate) -> app_client::Client {
    let mut client = client();
    client.handle(Input::Update(Box::new(update.clone())));
    for now in [0, MS, 5_000 * MS, 10_000 * MS] {
        client.frame(now);
    }
    while client.next_command().is_some() {}
    client
}

fn space(client: &mut app_client::Client) -> Option<SessionCommand> {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Space,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    client.next_command()
}

#[test]
fn space_presses_the_orange_button_of_every_prompt_story_as_a_click_does() {
    let states = prompt_states();
    assert!(
        states
            .iter()
            .any(|(name, _)| name.contains("space-submits-word")),
        "the prompt stories include the Magical Hack word catalog"
    );
    let mut pressed = 0;
    for (name, update) in &states {
        let Status::Deciding { decision } = &update.view.status else {
            unreachable!("every state is deciding");
        };
        let primary = (decision.prompt.buttons.iter()).find(|button| button.primary);
        let mut client = settled(update);
        let frame = client.frame(10_000 * MS + MS);
        let field = (frame.resolved.iter()).position(|element| {
            element.role == Role::Field && element.state.has(StateBits::FOCUSED)
        });
        let button = primary.filter(|button| button.enabled).and_then(|button| {
            (frame.resolved.iter())
                .rposition(|element| {
                    element.role == Role::Button && frame.name(element.name) == button.label
                })
                .map(|index| centre(frame, index))
        });
        if let Some(field) = field {
            let field_name = frame.name(frame.resolved[field].name).to_owned();
            assert_eq!(
                space(&mut client),
                None,
                "{name}: the focused field takes Space"
            );
            client.handle(Input::Device(DeviceInput::Text(TextChange::Insert(
                " ".to_owned(),
            ))));
            assert!(
                client.field(&field_name).text.ends_with(' '),
                "{name}: Space types a space into the focused field"
            );
            continue;
        }
        let Some(at) = button else {
            assert_eq!(
                space(&mut client),
                None,
                "{name}: with no enabled orange button, Space does nothing"
            );
            continue;
        };
        let by_key = space(&mut client);
        let mut client = settled(update);
        client.handle(pointer(PointerPhase::Down, at));
        client.handle(pointer(PointerPhase::Up, at));
        let by_click = client.next_command();
        assert!(
            by_click.is_some(),
            "{name}: a click on the orange button sends a command"
        );
        assert_eq!(by_key, by_click, "{name}: Space sends what the click sends");
        pressed += 1;
    }
    assert!(
        pressed > 0,
        "some prompt story shows an enabled orange button"
    );
}
