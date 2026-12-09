//! Edge cases of keyboard and controller focus that cross several features. Each of the seven
//! has one test, here or in the file named:
//!
//! - Confirm on a focused card while Return would press the orange button:
//!   `nav_routing::return_presses_the_focused_card_and_space_the_orange_button`.
//! - A focused card that leaves its zone:
//!   `focus_state::a_focused_card_that_leaves_its_zone_gives_the_focus_away`.
//! - A prompt that opens: `focus_state::focus_lands_on_the_first_choice_when_a_prompt_opens`;
//!   one that closes: `a_closing_prompt_leaves_no_focus_on_a_vanished_button` below.
//! - A sheet that opens and closes and restores focus:
//!   `focus_state::a_sheet_keeps_the_focus_inside_it_and_gives_it_back_when_it_closes`.
//! - The pointer moving while focus is shown: `focus_state::a_focused_card_shows_its_highlight_until_the_mouse_moves`;
//!   then a move event showing the highlight again: `a_move_after_the_mouse_shows_the_highlight_again` below.
//! - Disconnect with a card picked up:
//!   `release_held::a_picked_up_card_stays_picked_up_and_confirm_still_drops_it`.
//! - Disconnect with full control held, here together with a picked-up card:
//!   `a_disconnect_ends_the_hold_and_keeps_the_picked_up_card` below.

use app_client::Input;
use kit_frame::frame::{Place, Role};
use kit_ui::input::{Input as DeviceInput, Nav, NavEvent, NavPhase, PadEvent, PointerPhase};
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::SessionId;
use vellum_protocol::testing::ViewBuilder;

use super::flat_layer::{client, deciding, find, pointer, prompt};
use super::full_control_hold::{full_control, sent, trigger};
use super::pickup::{MS, SETTLED, at_scry, clicks, focus, held, nav};

#[test]
fn a_closing_prompt_leaves_no_focus_on_a_vanished_button() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    for now in [0, MS, 2 * MS] {
        client.prepare(now);
        client.frame(now);
    }
    let cancel = {
        let frame = client.frame(3 * MS);
        frame.resolved[find(frame, Role::Button, "Cancel")].id
    };
    assert_eq!(client.focus().map(|focus| focus.id), Some(cancel));

    // The decision is made: the next view has no prompt, so Cancel is gone.
    client.handle(Input::Update(Box::new(GameUpdate {
        session: SessionId(1),
        view: ViewBuilder::sample().build(),
    })));
    let mut now = 4 * MS;
    for _ in 0..200 {
        client.prepare(now);
        client.frame(now);
        now += 100 * MS;
    }
    let drawn: Vec<_> = client.frame(now).resolved.iter().map(|e| e.id).collect();
    if let Some(focus) = client.focus() {
        assert!(
            drawn.contains(&focus.id) || focus.place != Place::Layer,
            "focus is on {focus:?}, which is no longer drawn"
        );
    }
    assert!(!client.focus_shown(), "closing a prompt shows no highlight");
}

#[test]
fn a_move_after_the_mouse_shows_the_highlight_again() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    let before = client.focus().expect("the Island is focused");
    client.handle(pointer(PointerPhase::Move, glam::Vec2::new(3.0, 3.0)));
    assert!(!client.focus_shown());
    assert_eq!(client.focus(), Some(before), "the mouse leaves the focus");

    // A move event shows the hidden highlight again, moving from where the focus was.
    client.handle(Input::Device(DeviceInput::Nav(NavEvent {
        action: Nav::Right,
        phase: NavPhase::Down,
    })));
    assert!(client.focus_shown());
    assert!(
        client.focus().is_some(),
        "the move leaves the focus on a target"
    );
}

#[test]
fn a_disconnect_ends_the_hold_and_keeps_the_picked_up_card() {
    let (mut client, island) = at_scry();
    focus(&mut client, island);
    nav(&mut client, Nav::Confirm);
    assert!(held(&mut client, SETTLED + 2 * MS, island));
    let _ = sent(&mut client);

    client.handle(trigger(true));
    assert_eq!(full_control(&sent(&mut client).0), [true]);
    client.handle(trigger(false));
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Disconnected)));
    assert_eq!(full_control(&sent(&mut client).0), [false]);
    assert!(!client.full_control_held());
    assert!(held(&mut client, SETTLED + 3 * MS, island));
    assert_eq!(clicks(&mut client), [], "nothing was sent for the card");
}
