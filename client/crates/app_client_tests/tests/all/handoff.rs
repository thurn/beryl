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
        "start": {"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "wu-control", "seed": "1234"},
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
        "start": {"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "wu-control", "seed": "7", "colour": 3},
        "music": {"track": "menu", "variant": 1, "position_ms": 5000},
        "lobby": {"invite": "vellum://table"},
    });
    let handoff = handed(client(), &set).handoff();
    assert_eq!(
        handoff["start"],
        json!({"deck": "forgetful-fish", "effort": 40, "fair": false, "opponentDeck": "wu-control", "seed": "7"})
    );
    assert_eq!(handoff["screen"], "start");
}

#[test]
fn missing_or_strange_fields_leave_their_defaults() {
    let defaults = client().handoff();
    assert_eq!(
        defaults["start"],
        json!({"deck": "wu-control", "effort": 75, "fair": true, "opponentDeck": "random", "seed": ""})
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
        json!({"deck": "wu-control", "effort": 75, "fair": true, "opponentDeck": "random", "seed": "99"})
    );
}
