//! Reordering with keys (`Client` in `app_client/src/client/pickup.rs` and `item_pickup.rs`):
//! with focus on a card of an order tray or an item of an order prompt's row, Confirm picks it
//! up, left and right move it one place along the row, and Confirm sets it there with the same
//! `Click::Drop` that dragging it there sends. Cancel puts it back and sends nothing.

use app_client::command::SessionCommand;
use app_client::{Client, Input};
use game_table::table::labels::ABILITY_ROLE;
use glam::Vec2;
use kit_frame::frame::{Frame, Place};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Nav, NavEvent, NavPhase, PointerPhase};
use vellum_protocol::prompt::{Click, ClickRequest, ShapeBody};
use vellum_protocol::protocol::ObjectId;
use vellum_protocol::script::Subject;

use super::flat_layer::{centre, client, deciding, pointer, prompt};
use super::order_touch::{captured_order, card_index};

const MS: u64 = 1_000_000;

/// The Halimar Depths capture's library order tray, first to last.
const MEMORY_LAPSE: u16 = 274;
const METAMORPHOSE: u16 = 48;
const MAGICAL_HACK: u16 = 46;

/// A time after the capture's tray has settled, in milliseconds.
const AT_REST: u64 = 609_424;

fn nav(client: &mut Client, action: Nav) {
    for phase in [NavPhase::Down, NavPhase::Up] {
        client.handle(Input::Device(DeviceInput::Nav(NavEvent { action, phase })));
    }
}

fn clicks(client: &mut Client) -> Vec<Click> {
    std::iter::from_fn(|| client.next_command())
        .filter_map(|command| match command {
            SessionCommand::Click(ClickRequest { click, .. }) => Some(click),
            _ => None,
        })
        .collect()
}

fn moves(client: &mut Client, direction: Nav, count: usize) {
    for _ in 0..count {
        nav(client, direction);
    }
}

/// The library order tray, settled, with nothing queued.
fn library() -> Client {
    let (mut client, _, _) = captured_order();
    client.frame(AT_REST * MS);
    clicks(&mut client);
    client
}

/// Focuses the tray card `id`, with the highlight shown, as the move keys would.
fn focus_card(client: &mut Client, id: u16) {
    let frame = client.frame(AT_REST * MS);
    let element = frame.resolved[card_index(frame, id)];
    client.set_focus(element.id, element.place);
    client.show_focus();
}

fn card_centre(frame: &Frame, id: u16) -> Vec2 {
    centre(frame, card_index(frame, id))
}

/// The clicks that dragging the card `id` with the mouse onto where the card `onto` rests
/// sends.
fn dragged(id: u16, onto: u16) -> Vec<Click> {
    let mut client = library();
    let frame = client.frame(AT_REST * MS);
    let (start, end) = (card_centre(frame, id), card_centre(frame, onto));
    let mut at = AT_REST;
    for (phase, position) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, start + Vec2::new(0.0, -30.0)),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        at += 20;
        client.handle(pointer(phase, position));
        client.frame(at * MS);
    }
    clicks(&mut client)
}

/// The clicks that focusing the card `id`, pressing Confirm, moving it `count` times in
/// `direction` and pressing `last` sends.
fn keyed(id: u16, direction: Nav, count: usize, last: Nav) -> Vec<Click> {
    let mut client = library();
    focus_card(&mut client, id);
    nav(&mut client, Nav::Confirm);
    client.frame((AT_REST + 20) * MS);
    moves(&mut client, direction, count);
    client.frame((AT_REST + 40) * MS);
    nav(&mut client, last);
    client.frame((AT_REST + 60) * MS);
    clicks(&mut client)
}

fn drop(id: u16, at: u16) -> Click {
    Click::Drop {
        on: Subject::Object { slot: ObjectId(id) },
        pile: 1,
        at,
    }
}

#[test]
fn a_tray_card_moved_to_the_first_place_drops_as_a_drag_does() {
    let sent = keyed(MAGICAL_HACK, Nav::Left, 2, Nav::Confirm);
    assert_eq!(sent, [drop(MAGICAL_HACK, 0)]);
    assert_eq!(sent, dragged(MAGICAL_HACK, MEMORY_LAPSE));
}

#[test]
fn a_tray_card_moved_to_a_middle_place_drops_as_a_drag_does() {
    let sent = keyed(MEMORY_LAPSE, Nav::Right, 1, Nav::Confirm);
    // The protocol counts places before the moving card leaves the row.
    assert_eq!(sent, [drop(MEMORY_LAPSE, 2)]);
    assert_eq!(sent, dragged(MEMORY_LAPSE, METAMORPHOSE));
}

#[test]
fn a_tray_card_moved_to_the_last_place_drops_as_a_drag_does() {
    // A move past the end of the row leaves the card at the end.
    let sent = keyed(MEMORY_LAPSE, Nav::Right, 3, Nav::Confirm);
    assert_eq!(sent, [drop(MEMORY_LAPSE, 3)]);
    assert_eq!(sent, dragged(MEMORY_LAPSE, MAGICAL_HACK));
}

#[test]
fn cancel_puts_a_tray_card_back_and_sends_nothing() {
    assert_eq!(keyed(MEMORY_LAPSE, Nav::Right, 2, Nav::Cancel), []);
    // Moved back to where it began, the card is set where it lay, which sends nothing.
    let mut client = library();
    focus_card(&mut client, METAMORPHOSE);
    nav(&mut client, Nav::Confirm);
    nav(&mut client, Nav::Left);
    nav(&mut client, Nav::Right);
    nav(&mut client, Nav::Confirm);
    client.frame((AT_REST + 20) * MS);
    assert_eq!(clicks(&mut client), []);
}

/// A client asking for the order of three waiting triggers, settled.
fn triggers() -> Client {
    let mut view = prompt("Order the triggers");
    view.body = ShapeBody::Order {
        items: (1..=3).map(|id| Subject::Ability { id }).collect(),
    };
    let mut client = client();
    client.handle(deciding(view));
    client.frame(0);
    client.frame(MS);
    client
}

/// The index of the order item at `place`, counted from the first to resolve, which the row
/// names "1.", "2." and so on.
fn item(frame: &Frame, place: usize) -> usize {
    let prefix = format!("{}.", place + 1);
    (frame.resolved.iter())
        .position(|element| {
            element.role == ABILITY_ROLE
                && element.interactive
                && frame.name(element.name).starts_with(&prefix)
        })
        .expect("the row draws the item")
}

#[test]
fn an_order_item_moved_by_keys_drops_as_a_drag_does() {
    // The first to resolve, at the right, moved two places left to be the last.
    let mut client = triggers();
    let frame = client.frame(2 * MS);
    let first = frame.resolved[item(frame, 0)];
    assert_eq!(first.place, Place::Layer);
    client.set_focus(first.id, first.place);
    client.show_focus();
    nav(&mut client, Nav::Confirm);
    client.frame(3 * MS);
    assert_eq!(clicks(&mut client), [], "picking up sends nothing");
    moves(&mut client, Nav::Left, 2);
    client.frame(4 * MS);
    nav(&mut client, Nav::Confirm);
    client.frame(5 * MS);
    let sent = clicks(&mut client);
    let expected = Click::Drop {
        on: Subject::Ability { id: 1 },
        pile: 0,
        at: 3,
    };
    assert_eq!(sent, [expected]);

    // A drag let go just left of the last item's middle is dropped behind it.
    let mut client = triggers();
    let frame = client.frame(2 * MS);
    let (start, last) = (centre(frame, item(frame, 0)), centre(frame, item(frame, 2)));
    let end = last - Vec2::new(4.0, 0.0);
    for (phase, position) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, start - Vec2::new(30.0, 0.0)),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        client.handle(pointer(phase, position));
    }
    client.frame(3 * MS);
    assert_eq!(clicks(&mut client), sent, "the same click as the drag");
}

#[test]
fn cancel_puts_an_order_item_back_and_sends_nothing() {
    let mut client = triggers();
    let frame = client.frame(2 * MS);
    let first = frame.resolved[item(frame, 0)];
    client.set_focus(first.id, first.place);
    client.show_focus();
    nav(&mut client, Nav::Confirm);
    let frame = client.frame(3 * MS);
    let shown = (frame.resolved.iter())
        .filter(|element| element.role == ABILITY_ROLE && element.interactive)
        .count();
    assert_eq!(shown, 2, "the picked-up item leaves the row");
    nav(&mut client, Nav::Left);
    nav(&mut client, Nav::Cancel);
    let frame = client.frame(4 * MS);
    let shown = (frame.resolved.iter())
        .filter(|element| element.role == ABILITY_ROLE && element.interactive)
        .count();
    assert_eq!(shown, 3, "Cancel puts the item back in the row");
    assert_eq!(clicks(&mut client), [], "Cancel sends nothing");
}
