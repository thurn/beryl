//! Playing the manual table by focus: group keys walk its zones and controls, `Toggle selection`
//! (Shift+Return / right stick) synthesises Cmd-click multi-select, `Context menu` (Shift+F10 / M
//! / left stick) opens the context menu at the focused target, and pick-up mode (Confirm, moves,
//! Confirm) drops a card on a zone through `table_drop`.

use std::collections::BTreeSet;

use app_client::{Client, Input};
use game_manual::manual::drop::TARGET;
use glam::Vec2;
use kit_frame::frame::{Frame, Place, Role, StateBits};
use kit_scene::hit;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Key, KeyCode, KeyPhase, Modifiers, Nav, NavEvent, NavPhase, PadButton, PadEvent,
    Pointer, PointerKind, PointerPhase,
};
use vellum_protocol::protocol::{CardType, ObjectId, PlayerView, Side, TableAction, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, table};

use super::manual::{acts, client_at_table, middle, pointer};

const MS: u64 = 1_000_000;

fn nav(client: &mut Client, action: Nav) {
    client.handle(Input::Device(DeviceInput::Nav(NavEvent {
        action,
        phase: NavPhase::Down,
    })));
}

fn press_key(client: &mut Client, code: KeyCode, modifiers: Modifiers) {
    client.handle(Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers,
    })));
}

fn press_pad(client: &mut Client, button: PadButton) {
    client.handle(Input::Device(DeviceInput::Pad(PadEvent::Down(button))));
}

fn drag(client: &mut Client, from: Vec2, to: Vec2) {
    client.handle(pointer(PointerPhase::Down, from, Button::Primary));
    client.handle(pointer(PointerPhase::Move, to, Button::None));
    client.frame(MS);
    client.handle(pointer(PointerPhase::Up, to, Button::Primary));
}

fn two_creatures_view() -> (PlayerView, ObjectId, ObjectId) {
    let mut builder = ViewBuilder::new();
    let angel_card = builder.card(ZoneName::Battlefield, Side::YOU, "Serra Angel");
    angel_card.types = vec![CardType::Creature];
    let angel = angel_card.slot;
    let lions_card = builder.card(ZoneName::Battlefield, Side::YOU, "Savannah Lions");
    lions_card.types = vec![CardType::Creature];
    let lions = lions_card.slot;
    builder.card(ZoneName::Hand, Side::YOU, "Counterspell");
    builder.card(ZoneName::Graveyard, Side::YOU, "Brainstorm");
    builder.card(ZoneName::Library, Side::YOU, "Island");
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    view.table = Some(table(&view));
    (view, angel, lions)
}

fn slot_of(view: &PlayerView, zone: ZoneName, side: Side, name: &str) -> ObjectId {
    view.objects
        .iter()
        .find(|object| {
            object.zone == zone
                && object.zone_side.unwrap_or(object.owner) == side
                && object.name.as_deref() == Some(name)
        })
        .unwrap_or_else(|| panic!("no {name:?} in {zone:?} for {side:?}"))
        .slot
}

fn card_center(frame: &Frame, slot: ObjectId) -> Vec2 {
    let element = frame
        .resolved
        .iter()
        .find(|element| element.role == Role::Card && element.id.0 == u32::from(slot.0))
        .unwrap_or_else(|| panic!("no card element for slot {slot:?}"));
    element.corners.iter().copied().sum::<Vec2>() / 4.0
}

#[test]
fn group_keys_walk_the_manual_table_groups() {
    let (view, _, _) = two_creatures_view();
    let (mut client, _) = client_at_table(&view);

    let mut groups = BTreeSet::new();
    let mut saw_edge = false;
    for _ in 0..16 {
        nav(&mut client, Nav::NextGroup);
        client.frame(MS);
        let focus = client.focus().expect("group key focuses a target");
        if focus.place == Place::Layer {
            saw_edge = true;
        }
        if let Some(group) = focus.group {
            groups.insert(group);
        }
    }
    assert!(
        groups.len() >= 4,
        "expected hand, battlefield, piles, and edge groups, got {groups:?}"
    );
    assert!(
        saw_edge,
        "expected group keys to reach the manual table's edge controls"
    );
}

#[test]
fn toggle_selection_selects_two_cards_and_applies_a_command_like_cmd_click() {
    let (view, angel, lions) = two_creatures_view();

    // Pointer path: Cmd-click both creatures, then press T to tap them.
    let (mut pointer_client, frame) = client_at_table(&view);
    let cmd = Modifiers {
        command: true,
        ..Modifiers::default()
    };
    for slot in [angel, lions] {
        let pos = card_center(&frame, slot);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            pointer_client.handle(Input::Device(DeviceInput::Pointer(Pointer {
                id: 0,
                kind: PointerKind::Mouse,
                phase,
                position: pos,
                button: Button::Primary,
                wheel: Vec2::ZERO,
                modifiers: cmd,
            })));
        }
    }
    pointer_client.frame(MS);
    let option = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    press_key(&mut pointer_client, KeyCode::U, option);
    let pointer_acts = acts(&mut pointer_client);
    assert_eq!(pointer_acts.len(), 1, "{pointer_acts:?}");

    // Focus path: focus battlefield, toggle both cards with Shift+Return, then press Option+U.
    let (mut focus_client, _) = client_at_table(&view);
    nav(&mut focus_client, Nav::Group(2));
    focus_client.frame(MS);
    let first = focus_client
        .focus()
        .expect("focus on first battlefield card");
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    press_key(&mut focus_client, KeyCode::Enter, shift);
    focus_client.frame(MS);

    // Move to the other creature (try right, then left in case focus started on the right card).
    nav(&mut focus_client, Nav::Right);
    focus_client.frame(MS);
    if focus_client.focus().map(|f| f.id) == Some(first.id) {
        nav(&mut focus_client, Nav::Left);
        focus_client.frame(MS);
    }
    let second = focus_client
        .focus()
        .expect("focus on second battlefield card");
    assert_ne!(first.id, second.id, "moved focus to the second creature");
    press_key(&mut focus_client, KeyCode::Enter, shift);
    let frame = focus_client.frame(100 * MS).clone();
    for slot in [angel, lions] {
        let element = frame
            .resolved
            .iter()
            .find(|element| element.role == Role::Card && element.id.0 == u32::from(slot.0))
            .unwrap();
        assert_ne!(
            element.state.0 & StateBits::SELECTED,
            0,
            "card {slot:?} should be selected"
        );
    }
    press_key(&mut focus_client, KeyCode::U, option);
    let focus_acts = acts(&mut focus_client);
    assert_eq!(
        serde_json::to_value(&focus_acts).unwrap(),
        serde_json::to_value(&pointer_acts).unwrap(),
    );

    // Controller right-stick press also toggles selection.
    let (mut pad_client, _) = client_at_table(&view);
    nav(&mut pad_client, Nav::Group(2));
    pad_client.frame(MS);
    let focused_id = pad_client.focus().unwrap().id;
    press_pad(&mut pad_client, PadButton::RightStick);
    let frame = pad_client.frame(100 * MS).clone();
    let element = frame
        .resolved
        .iter()
        .find(|element| element.role == Role::Card && element.id == focused_id)
        .unwrap();
    assert_ne!(
        element.state.0 & StateBits::SELECTED,
        0,
        "right stick should select the focused card"
    );
}

#[test]
fn context_menu_opens_from_focus_and_runs_a_command_like_right_click() {
    let mut builder = ViewBuilder::new();
    let angel_card = builder.card(ZoneName::Battlefield, Side::YOU, "Serra Angel");
    angel_card.types = vec![CardType::Creature];
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    view.table = Some(table(&view));

    // Pointer path: right-click Serra Angel, then choose the first item with keyboard.
    let (mut pointer_client, frame) = client_at_table(&view);
    let pos = middle(&frame, Role::Card, "Serra Angel");
    pointer_client.handle(pointer(PointerPhase::Down, pos, Button::Secondary));
    pointer_client.frame(MS);
    press_key(
        &mut pointer_client,
        KeyCode::ArrowDown,
        Modifiers::default(),
    );
    press_key(&mut pointer_client, KeyCode::Enter, Modifiers::default());
    let pointer_acts = acts(&mut pointer_client);
    assert_eq!(pointer_acts.len(), 1, "{pointer_acts:?}");

    // Focus path with Shift+F10.
    let (mut focus_client, _) = client_at_table(&view);
    nav(&mut focus_client, Nav::Group(2));
    focus_client.frame(MS);
    press_key(
        &mut focus_client,
        KeyCode::F10,
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    let frame = focus_client.frame(MS).clone();
    assert!(
        frame
            .resolved
            .iter()
            .any(|element| element.role == Role::MenuItem),
        "Shift+F10 should open the context menu"
    );
    press_key(&mut focus_client, KeyCode::ArrowDown, Modifiers::default());
    press_key(&mut focus_client, KeyCode::Enter, Modifiers::default());
    let focus_acts = acts(&mut focus_client);
    assert_eq!(
        serde_json::to_value(&focus_acts).unwrap(),
        serde_json::to_value(&pointer_acts).unwrap(),
    );

    // Alias M and controller left-stick press also open the context menu.
    for trigger in [0_u8, 1] {
        let (mut client, _) = client_at_table(&view);
        nav(&mut client, Nav::Group(2));
        client.frame(MS);
        if trigger == 0 {
            press_key(&mut client, KeyCode::M, Modifiers::default());
        } else {
            press_pad(&mut client, PadButton::LeftStick);
        }
        let frame = client.frame(MS).clone();
        assert!(
            frame
                .resolved
                .iter()
                .any(|element| element.role == Role::MenuItem),
            "trigger {trigger} should open the context menu"
        );
    }
}

#[test]
fn pick_up_mode_drops_a_card_on_the_graveyard_like_dragging_it() {
    let (view, _, _) = two_creatures_view();
    let counterspell = slot_of(&view, ZoneName::Hand, Side::YOU, "Counterspell");
    let graveyard = slot_of(&view, ZoneName::Graveyard, Side::YOU, "Brainstorm");

    // Pointer path: drag Counterspell from hand onto the graveyard.
    let (mut pointer_client, frame) = client_at_table(&view);
    let from = card_center(&frame, counterspell);
    let to = card_center(&frame, graveyard);
    let gy_bounds = hit::bounds(
        frame
            .resolved
            .iter()
            .find(|element| element.role == Role::Card && element.id.0 == u32::from(graveyard.0))
            .unwrap(),
    );
    drag(&mut pointer_client, from, to);
    let pointer_acts: Vec<TableAction> = acts(&mut pointer_client);
    assert_eq!(pointer_acts.len(), 1, "{pointer_acts:?}");

    // Focus path: focus Counterspell in hand, Confirm to pick up, move to the graveyard, Confirm.
    let (mut focus_client, _) = client_at_table(&view);
    nav(&mut focus_client, Nav::Group(1));
    focus_client.frame(MS);
    assert_eq!(
        focus_client.focus().map(|f| f.id.0),
        Some(u32::from(counterspell.0)),
        "Group(1) focuses Counterspell in hand"
    );
    nav(&mut focus_client, Nav::Confirm);
    focus_client.frame(MS);

    // Steer the picked-up card toward the graveyard until the drop-target outline matches it.
    let mut reached_graveyard = false;
    let mut cur = from;
    let mut visited = Vec::new();
    for step_index in 0..10_u64 {
        let delta = to - cur;
        let dir = if delta.x.abs() >= delta.y.abs() {
            if delta.x >= 0.0 {
                Nav::Right
            } else {
                Nav::Left
            }
        } else if delta.y >= 0.0 {
            Nav::Down
        } else {
            Nav::Up
        };
        nav(&mut focus_client, dir);
        let frame = focus_client.frame((step_index + 2) * MS).clone();
        if let Some(outline) = frame
            .resolved
            .iter()
            .find(|element| frame.name(element.name) == TARGET)
        {
            let drawn = hit::bounds(outline);
            cur = Vec2::new(drawn.x + drawn.width / 2.0, drawn.y + drawn.height / 2.0);
            visited.push((dir, drawn));
            if (drawn.x - gy_bounds.x).abs() < 4.0 && (drawn.y - gy_bounds.y).abs() < 4.0 {
                reached_graveyard = true;
                break;
            }
        }
    }
    assert!(
        reached_graveyard,
        "pick-up mode moves should reach graveyard {gy_bounds:?}; visited {visited:?}"
    );
    nav(&mut focus_client, Nav::Confirm);
    let focus_acts = acts(&mut focus_client);
    assert_eq!(
        serde_json::to_value(&focus_acts).unwrap(),
        serde_json::to_value(&pointer_acts).unwrap(),
    );
}

#[test]
fn cancel_puts_a_picked_up_manual_card_back_without_acting() {
    let (view, _, _) = two_creatures_view();
    let (mut client, _) = client_at_table(&view);
    nav(&mut client, Nav::Group(1));
    client.frame(MS);
    nav(&mut client, Nav::Confirm);
    client.frame(MS);
    nav(&mut client, Nav::Right);
    let frame = client.frame(2 * MS).clone();
    assert!(
        frame
            .resolved
            .iter()
            .any(|element| frame.name(element.name) == TARGET),
        "moving a picked-up card outlines a drop target"
    );

    nav(&mut client, Nav::Cancel);
    let frame = client.frame(3 * MS).clone();
    assert!(
        !frame
            .resolved
            .iter()
            .any(|element| frame.name(element.name) == TARGET),
        "Cancel clears the drop target outline"
    );
    assert!(acts(&mut client).is_empty(), "Cancel sends no table action");
}

#[test]
fn nav_bindings_take_precedence_over_table_shortcuts() {
    use app_client::settings::Settings;

    let (view, _, _) = two_creatures_view();
    let (mut client, _) = client_at_table(&view);

    // Tab is bound to both `next_group` (global nav) and `phase.next` (table shortcut).
    // Navigation runs first, so Tab walks groups and sends no table action.
    press_key(&mut client, KeyCode::Tab, Modifiers::default());
    client.frame(MS);
    let first = client.focus().expect("Tab focuses the first group");
    assert!(acts(&mut client).is_empty(), "Tab should not advance phase");

    // Shift+Tab walks to the previous group rather than triggering `phase.next_with_action`.
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    press_key(&mut client, KeyCode::Tab, shift);
    client.frame(MS);
    let previous = client.focus().expect("Shift+Tab moves focus to a group");
    assert_ne!(previous.group, first.group);
    assert!(
        acts(&mut client).is_empty(),
        "Shift+Tab should not advance phase"
    );

    // Space is `primary` in global nav, which does nothing on the manual table, so it falls
    // through to `phase.next` in `table::shortcut`.
    press_key(&mut client, KeyCode::Space, Modifiers::default());
    assert_eq!(
        acts(&mut client).len(),
        1,
        "Space falls through to phase.next"
    );

    // A controller button bound to a manual table command runs it when nav does not claim it.
    let mut settings = Settings::default();
    settings
        .input
        .controller
        .insert("library.draw".to_owned(), Some("select".to_owned()));
    client.handle(Input::Settings(settings));
    press_pad(&mut client, PadButton::Select);
    let pad_acts = acts(&mut client);
    assert_eq!(pad_acts.len(), 1, "Select should run library.draw");
}
