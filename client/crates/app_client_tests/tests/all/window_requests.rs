//! What the client asks the host for the window: the player's attention for a prompt that
//! starts waiting while the window has no focus. The pointer's shape over a text field is
//! tested with the field, in `text_field.rs`.

use app_client::command::Request;
use app_client::{Client, Input};
use kit_ui::input::{Input as DeviceInput, Lifecycle};

use super::flat_layer::{client, deciding, prompt};

fn focus(client: &mut Client, focused: bool) {
    client.handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Focused(
        focused,
    ))));
}

fn attention_count(client: &mut Client) -> usize {
    std::iter::from_fn(|| client.next_request())
        .filter(|request| *request == Request::Attention)
        .count()
}

#[test]
fn a_prompt_that_starts_while_unfocused_asks_for_attention_once() {
    let mut client = client();
    focus(&mut client, false);
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert_eq!(attention_count(&mut client), 1);
    // The same decision shown again is not news.
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert_eq!(attention_count(&mut client), 0);
}

#[test]
fn a_focused_window_or_an_already_waiting_prompt_asks_for_nothing() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert_eq!(attention_count(&mut client), 0, "the window has focus");
    // The prompt was waiting before focus was lost.
    focus(&mut client, false);
    client.handle(deciding(prompt("Pay {1}{U}")));
    assert_eq!(attention_count(&mut client), 0);
}
