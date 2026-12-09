//! Space presses the prompt's primary (orange) button in every prompt, as it does in Arena, not
//! only at a priority. Each prompt state that the embedded prompt stories hold is given to a
//! fresh client: Space must send the same command as a click on the enabled primary button,
//! nothing when that button is disabled or absent, and nothing while a text field has the focus,
//! where Space types a space instead. A state reached by a press on a catalog entry is also
//! reached the way a player reaches it, by pressing that entry with the pointer, which gives a
//! scrolling list the keyboard focus, and then pressing Space with the pointer over the list.

use app_client::Input;
use app_client::command::Reply;
use app_client::command::SessionCommand;
use app_client::driver::Recording;
use game_hud::prompts::catalog;
use game_probe::story::{Body, Story};
use game_table::words::Words;
use kit_frame::frame::{Role, StateBits};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers, PointerPhase, TextChange};
use serde::Deserialize;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{Click, ClickReply, ClickRequest, PromptView, ShapeBody};
use vellum_protocol::protocol::Status;

use super::flat_layer::{centre, client, pointer};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// A prompt state that a press on a catalog entry led to: the view before the press, the
/// entry's label, and the prompt the click reply sent.
struct Picked {
    before: GameUpdate,
    entry: String,
    reply: Box<PromptView>,
}

/// Every prompt state of the embedded stories kept under `game_hud/stories/prompts/`, named by
/// its story: each view that asks the viewer to decide, and each recorded click reply that
/// changes the prompt, such as a pick that lights "Submit 1", put in place of the prompt of the
/// view it answered. A state that a press on a catalog entry led to comes with that press.
fn prompt_states() -> Vec<(String, GameUpdate, Option<Picked>)> {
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
            states.push((source.name.to_string(), view.clone(), None));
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
            let before = answered
                .expect("a click reply answers a recorded view")
                .clone();
            let mut update = before.clone();
            let Status::Deciding { decision } = &mut update.view.status else {
                unreachable!("the view is deciding");
            };
            // A searchable catalog shows the entries its typed query matches, which the reply
            // alone does not replay, so only a catalog without a search field is pressed again.
            let searchable = catalog::is_searchable(&decision.prompt);
            let picked = match (&request.click, &decision.prompt.body) {
                (Click::Entry { index }, ShapeBody::Catalog { entries, .. }) if !searchable => {
                    Some(Picked {
                        before,
                        entry: Words::english().format(&entries[usize::from(*index)]),
                        reply: prompt.clone(),
                    })
                }
                _ => None,
            };
            decision.prompt = prompt;
            let name = format!("{} after {:?}", source.name, request.click);
            states.push((name, update, picked));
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
    for story in ["space-submits-word", "space-submits-scrolled-word"] {
        assert!(
            states.iter().any(|(name, ..)| name.contains(story)),
            "the prompt stories include {story}"
        );
    }
    let mut pressed = 0;
    for (name, update, _) in &states {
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
                    element.role == Role::Button
                        && Words::english().format(&button.label) == frame.name(element.name)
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

/// A client that showed `picked.before`, took a pointer press on the entry `picked.entry`, got
/// the click reply, and has the pointer resting over that entry, with nothing left to send.
fn pressed_entry(picked: &Picked) -> app_client::Client {
    let mut client = settled(&picked.before);
    let frame = client.frame(10_000 * MS + MS);
    let entry = (frame.resolved.iter())
        .rposition(|element| {
            element.role == Role::Button && frame.name(element.name) == picked.entry
        })
        .expect("the catalog shows the pressed entry");
    let at = centre(frame, entry);
    client.handle(pointer(PointerPhase::Down, at));
    client.handle(pointer(PointerPhase::Up, at));
    assert!(
        matches!(client.next_command(), Some(SessionCommand::Click(_))),
        "a press on {:?} sends a click",
        picked.entry
    );
    client.handle(Input::Reply(Reply::Click(Ok(ClickReply::Open {
        prompt: picked.reply.clone(),
    }))));
    client.handle(pointer(PointerPhase::Move, at));
    for now in [11_000 * MS, 20_000 * MS] {
        client.frame(now);
    }
    while client.next_command().is_some() {}
    client
}

/// A press on a catalog entry inside a list that scrolls used to give the list the keyboard
/// focus, and Space then went to the list, which has no press, so Space did nothing although
/// "Submit 1" was lit (Crystal Spray's ten words).
#[test]
fn space_presses_the_orange_button_after_a_press_on_a_catalog_entry() {
    let mut pressed = 0;
    for (name, _, picked) in prompt_states() {
        let Some(picked) = picked else {
            continue;
        };
        let Some(primary) = (picked.reply.buttons.iter()).find(|button| button.primary) else {
            continue;
        };
        if !primary.enabled {
            continue;
        }
        let mut client = pressed_entry(&picked);
        let by_key = space(&mut client);
        let mut client = pressed_entry(&picked);
        let frame = client.frame(20_000 * MS + MS);
        let button = (frame.resolved.iter())
            .rposition(|element| {
                element.role == Role::Button
                    && Words::english().format(&primary.label) == frame.name(element.name)
            })
            .unwrap_or_else(|| panic!("{name}: the orange button {:?} is shown", primary.label));
        let at = centre(frame, button);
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
        pressed >= 2,
        "both word catalogs reach a lit orange button after a press on an entry"
    );
}
