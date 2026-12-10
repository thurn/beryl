//! Dragging with a host-issued Auto Tap preview on desktop and phone.

use app_client::command::Reply;
use app_client::{Client, Input};
use game_play::light::{MarkSpan, Span};
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::input::{Button, Modifiers, Pointer, PointerKind, PointerPhase};
use serde_json::json;
use vellum_protocol::PlayerView;
use vellum_protocol::ipc::{TableActReply, TableRefusalReason, TableRefused};
use vellum_protocol::protocol::{CardType, ObjectId, Side, ZoneName};
use vellum_protocol::script::{Mark, Subject};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, table};

use super::manual::{acts, client_in, middle};

const MS: u64 = 1_000_000;

fn fixture(preview: bool) -> (PlayerView, ObjectId) {
    let mut view = ViewBuilder::new();
    view.card(ZoneName::Hand, Side::YOU, "Memory Lapse").types = vec![CardType::Instant];
    let island = view.card(ZoneName::Battlefield, Side::YOU, "Island");
    island.types = vec![CardType::Land];
    let island = island.slot;
    view.script(ScriptBuilder::reset().build());
    let mut view = view.build();
    let mut manual = table(&view);
    manual.assists.auto_tap = true;
    if preview {
        manual
            .auto_tap
            .insert(manual.orders.you.hand[0], vec![island]);
    }
    view.table = Some(manual);
    (view, island)
}

fn pointer(client: &mut Client, kind: PointerKind, phase: PointerPhase, at: Vec2) {
    client.handle(Input::Device(kit_ui::input::Input::Pointer(Pointer {
        id: 0,
        kind,
        phase,
        position: at,
        button: if phase == PointerPhase::Move && kind == PointerKind::Mouse {
            Button::None
        } else {
            Button::Primary
        },
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    })));
}

fn drag(client: &mut Client, frame: &Frame, kind: PointerKind, now: u64) -> (Vec2, Vec2) {
    let from = middle(frame, Role::Card, "Memory Lapse");
    let to = middle(frame, Role::Card, "Island");
    pointer(client, kind, PointerPhase::Down, from);
    client.frame(now + MS);
    client.frame(now + 160 * MS);
    pointer(client, kind, PointerPhase::Move, to);
    client.frame(now + 161 * MS);
    (from, to)
}

fn highlighted(client: &Client, source: ObjectId) -> bool {
    client.lit().open().iter().any(|open| {
        open.ends.is_none()
            && open.span
                == Span::Mark(MarkSpan {
                    mark: Mark::Suggested,
                    on: Subject::Object { slot: source },
                })
    })
}

#[test]
fn preview_marks_follow_mouse_and_touch_and_cancel_without_casting() {
    for (width, height, kind) in [
        (1600.0, 900.0, PointerKind::Mouse),
        (390.0, 844.0, PointerKind::Touch),
    ] {
        let (view, source) = fixture(true);
        let (mut client, frame) = client_in(&view, width, height);
        let (hand, cast_area) = drag(&mut client, &frame, kind, 0);
        assert!(highlighted(&client, source), "{kind:?}");
        pointer(&mut client, kind, PointerPhase::Move, hand);
        client.frame(162 * MS);
        assert!(!highlighted(&client, source));
        pointer(&mut client, kind, PointerPhase::Move, cast_area);
        client.frame(163 * MS);
        assert!(highlighted(&client, source));
        pointer(&mut client, kind, PointerPhase::Cancel, cast_area);
        client.frame(164 * MS);
        let frame = client.frame(900 * MS).clone();
        assert!(!highlighted(&client, source));
        assert!(acts(&mut client).is_empty());

        let (_, cast_area) = drag(&mut client, &frame, kind, 900 * MS);
        assert!(highlighted(&client, source), "{kind:?} after cancel");
        pointer(&mut client, kind, PointerPhase::Up, cast_area);
        client.frame(1062 * MS);
        assert!(!highlighted(&client, source));
        let actions = acts(&mut client);
        assert_eq!(actions.len(), 1, "{kind:?}: {actions:?}");
        let wire = serde_json::to_value(actions[0].clone()).unwrap();
        let manual = view.table.as_ref().unwrap();
        let spell = manual.orders.you.hand[0];
        let reference = &manual
            .object_actions
            .iter()
            .find(|entry| entry.subject == Subject::Object { slot: spell })
            .unwrap()
            .reference;
        assert_eq!(wire, json!({ "auto_tap": { "spell": reference } }));
    }
}

#[test]
fn an_unpayable_drop_follows_the_manual_destination() {
    for (width, height, kind) in [
        (1600.0, 900.0, PointerKind::Mouse),
        (390.0, 844.0, PointerKind::Touch),
    ] {
        let (view, source) = fixture(false);
        let (mut client, frame) = client_in(&view, width, height);
        let (_, to) = drag(&mut client, &frame, kind, 0);
        assert!(!highlighted(&client, source));
        pointer(&mut client, kind, PointerPhase::Up, to);
        let actions = acts(&mut client);
        assert_eq!(actions.len(), 1);
        let wire = serde_json::to_value(actions[0].clone()).unwrap();
        assert_eq!(wire["move"]["to"], "battlefield");
    }
}

#[test]
fn a_view_change_during_a_drag_can_only_submit_the_original_reference() {
    let (mut view, source) = fixture(true);
    let spell = view.table.as_ref().unwrap().orders.you.hand[0];
    let (mut client, frame) = client_in(&view, 1600.0, 900.0);
    let (hand, to) = drag(&mut client, &frame, PointerKind::Mouse, 0);
    assert!(highlighted(&client, source));

    let action = view
        .table
        .as_mut()
        .unwrap()
        .object_actions
        .iter_mut()
        .find(|entry| entry.subject == Subject::Object { slot: spell })
        .unwrap();
    let original = action.reference.clone();
    let mut newer = serde_json::to_value(&original).unwrap();
    newer["view"] = "newer".into();
    action.reference = serde_json::from_value(newer).unwrap();
    view.script = Some(vellum_protocol::script::Script::default());
    client.handle(Input::Update(Box::new(vellum_protocol::GameUpdate {
        session: vellum_protocol::SessionId(1),
        view,
    })));
    client.frame(162 * MS);
    assert!(!highlighted(&client, source));

    pointer(&mut client, PointerKind::Mouse, PointerPhase::Up, to);
    let actions = acts(&mut client);
    assert_eq!(actions.len(), 1);
    assert_eq!(
        serde_json::to_value(&actions[0]).unwrap(),
        json!({ "auto_tap": { "spell": original } })
    );
    client.frame(163 * MS);
    let drop = middle(client.frame(700 * MS), Role::Card, "Memory Lapse");
    assert!(
        drop.distance(to) < drop.distance(hand),
        "the spell is waiting at the drop"
    );

    client.handle(Input::Reply(Reply::TableAct(TableActReply::Refused(
        TableRefused {
            refused: TableRefusalReason::Stale,
            blocked_by: None,
        },
    ))));
    client.frame(701 * MS);
    let returned = middle(client.frame(1500 * MS), Role::Card, "Memory Lapse");
    assert!(
        returned.distance(hand) < 2.0,
        "the refused spell returned to hand"
    );
}

#[test]
fn clicking_a_previewable_card_still_uses_manual_play() {
    let (view, _) = fixture(true);
    let (mut client, frame) = client_in(&view, 1600.0, 900.0);
    let from = middle(&frame, Role::Card, "Memory Lapse");
    pointer(&mut client, PointerKind::Mouse, PointerPhase::Down, from);
    pointer(&mut client, PointerKind::Mouse, PointerPhase::Up, from);
    let actions = acts(&mut client);
    assert_eq!(actions.len(), 1);
    assert_eq!(
        serde_json::to_value(&actions[0]).unwrap()["move"]["to"],
        "play"
    );
}
