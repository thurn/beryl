//! The state one version of the library hands to the next when the app updates itself while
//! it runs (`Client::handoff` and `Client::apply_handoff`): a player on the start screen keeps
//! the deck, AI effort, fair deal and seed they had set, and where keyboard focus was.

use app_client::{Client, Config, Input};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Insets, Size};
use serde_json::{Value, json};
use vellum_messages::Msg;
use vellum_protocol::AgentView;

/// A client at 1440 by 900 with the host's one agent, which puts it on the start screen.
fn client() -> Client {
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1440.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Agents(vec![AgentView {
        name: "random".to_owned(),
        title: Msg::literal("RANDOM"),
        description: Msg::literal("The random agent"),
    }]));
    client.frame(1_000_000);
    client
}

/// The start form's handoff with `changes` set over the defaults, so that a test names only the
/// controls it cares about and not the Commander ones (`commander`, `commanderGame`,
/// `opponents`) that it leaves at their defaults.
fn form(changes: &Value) -> Value {
    let mut form = client().handoff()["start"].clone();
    for (name, value) in changes.as_object().expect("changes are an object") {
        form[name] = value.clone();
    }
    form
}

/// `client` after taking over `handoff` and drawing a frame.
fn handed(mut client: Client, handoff: &Value) -> Client {
    client.apply_handoff(handoff);
    client.frame(2_000_000);
    client
}

#[test]
fn a_fresh_client_given_the_handoff_hands_off_the_same_form_screen_and_focus() {
    let set = json!({
        "screen": "start",
        "start": form(&json!({"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "dimir-hogaak", "seed": "1234"})),
        "focus": "seed",
    });
    let first = handed(client(), &set);
    let handoff = first.handoff();
    assert_eq!(handoff, set, "the client hands off what it was set to");
    assert_eq!(
        first.field("seed").text,
        "1234",
        "the seed field shows the seed"
    );
    let second = handed(client(), &handoff);
    assert_eq!(second.handoff(), handoff);
}

#[test]
fn fields_it_does_not_know_are_ignored() {
    let set = json!({
        "screen": "start",
        "start": form(&json!({"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "dimir-hogaak", "seed": "7", "colour": 3})),
        "music": {"track": "menu", "variant": 1, "position_ms": 5000},
        "lobby": {"invite": "vellum://table"},
    });
    let handoff = handed(client(), &set).handoff();
    assert_eq!(
        handoff["start"],
        form(
            &json!({"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "dimir-hogaak", "seed": "7"})
        )
    );
    assert_eq!(handoff["screen"], "start");
}

#[test]
fn missing_or_strange_fields_leave_their_defaults() {
    let defaults = client().handoff();
    assert_eq!(
        defaults["start"],
        form(
            &json!({"deck": "random", "effort": 75, "fair": true, "opponentDeck": "random", "seed": ""})
        )
    );
    for handoff in [
        json!({}),
        json!({"screen": "nowhere"}),
        json!({"start": {"effort": "lots", "deck": "no-such-deck", "fair": 1}}),
        json!("not an object"),
    ] {
        let after = handed(client(), &handoff).handoff();
        assert_eq!(after["start"], defaults["start"], "{handoff}");
        assert_eq!(after["screen"], "start", "{handoff}");
    }
    let only_seed = handed(client(), &json!({"start": {"seed": "99"}})).handoff();
    assert_eq!(
        only_seed["start"],
        form(
            &json!({"deck": "random", "effort": 75, "fair": true, "opponentDeck": "random", "seed": "99"})
        )
    );
}

#[test]
fn a_resumed_game_wins_over_the_menu_in_either_arrival_order() {
    use app_screens::screens::{
        Screen,
        start::{Message, menu::MenuAction},
    };
    use kit_ui::element::Action;
    use vellum_protocol::{
        protocol::Status,
        testing::{ScriptBuilder, ViewBuilder},
    };

    for first in [true, false] {
        let mut client = client();
        let preview = Action::new(Message::Menu(MenuAction::Preview));
        if first {
            client.dispatch(&preview);
            client.frame(2_000_000);
            assert_eq!(client.screen(), Screen::Start);
        }
        let mut view = ViewBuilder::sample();
        view.script(ScriptBuilder::reset().build());
        let mut update = view.update();
        update.view.status = Status::Thinking;
        client.handle(Input::Update(Box::new(update)));
        if !first {
            client.dispatch(&preview);
        }
        client.frame(3_000_000);
        assert_eq!(client.screen(), Screen::Game);
        assert!(!client.sheet_open());
    }
}
