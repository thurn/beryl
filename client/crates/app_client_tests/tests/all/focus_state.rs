//! The client's one keyboard focus (`Client::focus`): where it goes when a prompt opens, when
//! the thing it is on leaves the table, and when a sheet opens over the table and closes, and
//! how the highlight shows on a table card and hides when the mouse moves.

use app_client::{Client, Input};
use app_screens::screens::settings::Message as SettingsMessage;
use kit_frame::frame::{ElementId, Frame, Place, Role, StateBits};
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers, PointerPhase};
use vellum_protocol::protocol::{ObjectId, Side, ZoneName};

use super::flat_layer::{client, deciding, find, pointer, prompt};

/// A millisecond, in the nanoseconds `Client::frame` takes.
const MS: u64 = 1_000_000;

/// The frame at `now`, prepared first as a host prepares every frame.
fn tick(client: &mut Client, now: u64) -> &Frame {
    client.prepare(now);
    client.frame(now)
}

/// The id of the flat element `name` with `role` in `frame`.
fn id_of(frame: &Frame, role: Role, name: &str) -> ElementId {
    frame.resolved[find(frame, role, name)].id
}

/// The viewer's Counterspell in their hand in `input`'s view.
fn counterspell(input: &Input) -> ObjectId {
    let Input::Update(update) = input else {
        unreachable!("`deciding` makes an update");
    };
    (update.view.objects.iter())
        .find(|object| {
            object.zone == ZoneName::Hand
                && object.owner == Side::YOU
                && object.name.as_deref() == Some("Counterspell")
        })
        .expect("the sample hand holds a Counterspell")
        .slot
}

/// The table card of `slot` in `frame`: its place and state.
fn card(frame: &Frame, slot: ObjectId) -> Option<(Place, StateBits)> {
    (frame.resolved.iter())
        .find(|element| {
            element.role == Role::Card
                && element.place != Place::Layer
                && element.id.0 == u32::from(slot.0)
        })
        .map(|element| (element.place, element.state))
}

/// A client deciding a mana payment, its view played out and its prompt drawn, and the slot
/// of the viewer's Counterspell in hand.
fn paying() -> (Client, ObjectId) {
    let mut client = client();
    let input = deciding(prompt("Pay {1}{U}"));
    let slot = counterspell(&input);
    client.handle(input);
    tick(&mut client, 0);
    tick(&mut client, MS);
    (client, slot)
}

#[test]
fn focus_lands_on_the_first_choice_when_a_prompt_opens() {
    let (mut client, _) = paying();
    let frame = tick(&mut client, 2 * MS);
    // The dock stacks Cancel over Auto Pay, so Cancel comes first in tree order.
    let cancel = id_of(frame, Role::Button, "Cancel");
    let focus = client
        .focus()
        .expect("the prompt's first button takes the focus");
    assert_eq!((focus.id, focus.place), (cancel, Place::Layer));
    // The highlight is hidden until a navigation event shows it, so the layer's focus is left
    // alone and nothing is drawn focused.
    assert!(!client.focus_shown());
    let frame = tick(&mut client, 3 * MS);
    let cancel = &frame.resolved[find(frame, Role::Button, "Cancel")];
    assert!(!cancel.state.has(StateBits::FOCUSED));
    client.show_focus();
    let frame = tick(&mut client, 4 * MS);
    let cancel = &frame.resolved[find(frame, Role::Button, "Cancel")];
    assert!(
        cancel.state.has(StateBits::FOCUSED),
        "the layer follows a shown focus"
    );
}

#[test]
fn a_focused_card_shows_its_highlight_until_the_mouse_moves() {
    let (mut client, slot) = paying();
    let (place, _) = card(tick(&mut client, 2 * MS), slot).expect("the hand card is drawn");
    client.set_focus(ElementId(u32::from(slot.0)), place);
    client.show_focus();
    let (_, state) = card(tick(&mut client, 3 * MS), slot).unwrap();
    assert!(
        state.has(StateBits::FOCUSED),
        "a shown table focus draws the card focused"
    );
    // A table focus takes the layer's focus away, so Return does not press a button behind it.
    let frame = tick(&mut client, 4 * MS);
    let cancel = &frame.resolved[find(frame, Role::Button, "Cancel")];
    assert!(!cancel.state.has(StateBits::FOCUSED));
    client.handle(pointer(PointerPhase::Move, glam::Vec2::new(5.0, 5.0)));
    assert!(!client.focus_shown());
    let (_, state) = card(tick(&mut client, 5 * MS), slot).unwrap();
    assert!(
        !state.has(StateBits::FOCUSED),
        "moving the mouse hides the highlight"
    );
    let focus = client
        .focus()
        .expect("hiding the highlight keeps the focus");
    assert_eq!(focus.id.0, u32::from(slot.0));
}

#[test]
fn a_focused_card_that_leaves_its_zone_gives_the_focus_away() {
    let (mut client, slot) = paying();
    let mut input = deciding(prompt("Pay {1}{U}"));
    let (place, _) = card(tick(&mut client, 2 * MS), slot).expect("the hand card is drawn");
    client.set_focus(ElementId(u32::from(slot.0)), place);
    // The Counterspell is exiled from the hand, with the same decision still open.
    let Input::Update(update) = &mut input else {
        unreachable!();
    };
    for object in &mut update.view.objects {
        if object.slot == slot {
            object.zone = ZoneName::Exile;
        }
    }
    client.handle(input);
    let mut now = 3 * MS;
    while card(tick(&mut client, now), slot).is_some_and(|(drawn, _)| drawn == place) {
        now += 100 * MS;
        assert!(now < 10_000 * MS, "the card leaves the hand");
    }
    tick(&mut client, now + MS);
    let focus = client.focus().expect("focus moves on, not away");
    assert_ne!(
        (focus.id, focus.place),
        (ElementId(u32::from(slot.0)), place)
    );
    // Until table objects are listed as targets, no other card of the hand is one, so focus
    // goes to the main action button, Auto Pay. Once they are, it goes to the hand card
    // nearest to where the Counterspell was.
    let frame = tick(&mut client, now + 2 * MS);
    let auto_pay = id_of(frame, Role::Button, "Auto Pay");
    assert!(
        focus.place == place || (focus.place == Place::Layer && focus.id == auto_pay),
        "{focus:?} is another hand card or the main button"
    );
}

#[test]
fn a_sheet_keeps_the_focus_inside_it_and_gives_it_back_when_it_closes() {
    let (mut client, _) = paying();
    let frame = tick(&mut client, 2 * MS);
    let cancel = id_of(frame, Role::Button, "Cancel");
    assert_eq!(client.focus().map(|focus| focus.id), Some(cancel));
    client.dispatch(&Action::new(SettingsMessage::Open));
    // The sheet comes in over a few frames, and focus moves into it once a press reaches its
    // first control.
    let mut now = 3 * MS;
    while client.focus().is_none_or(|focus| focus.id == cancel) && now < 2_000 * MS {
        tick(&mut client, now);
        now += 16 * MS;
    }
    let inside = client
        .focus()
        .expect("the sheet's first control takes the focus");
    assert_eq!(inside.place, Place::Layer);
    assert_ne!(inside.id, cancel);
    client.handle(Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Escape,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    })));
    let frame = tick(&mut client, now);
    assert!(
        (frame.resolved.iter()).all(|element| frame.name(element.name) != "Music"),
        "Escape closed the sheet"
    );
    // The settings sheet takes the screen's place, so the game screen comes back with new
    // ids, and focus goes to the control nearest to where it was: Cancel again.
    let cancel = id_of(tick(&mut client, now + 2_000 * MS), Role::Button, "Cancel");
    let frame = tick(&mut client, now + 2_001 * MS).clone();
    let focus = client.focus().map(|focus| focus.id);
    let named = (frame.resolved.iter())
        .find(|element| Some(element.id) == focus)
        .map(|element| frame.name(element.name).to_owned());
    assert_eq!(
        focus,
        Some(cancel),
        "closing the sheet gives the focus back, not {named:?}"
    );
}
