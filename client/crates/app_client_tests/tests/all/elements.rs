//! The app's shortcuts and its flat layer's anchors to game objects.

use app_client::Input;
use app_client::command::{Request, SessionCommand};
use game_hud::hud::anchors::{anchor_target, spot_of};
use game_table::table::{HudAnchor, Table};
use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::{ElementId, Frame, FrameBuilder, Role, StateBits};
use kit_ui::element::{Anchor, Chord, row, text};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers, Tier};
use kit_ui::layout::Layer;
use vellum_protocol::prompt::{ButtonId, Click, ClickRequest};
use vellum_protocol::protocol::Side;
use vellum_protocol::script::Subject;

use crate::common::{MS, before, empty_frame, show, three_beats};
use crate::flat_layer::{client, deciding, decision, prompt};

/// The resolved element of `role` named `name`: its id and its box as (left, top, width,
/// height).
fn find(frame: &Frame, role: Role, name: &str) -> (ElementId, [f32; 4]) {
    let element = (frame.resolved.iter())
        .find(|element| element.role == role && frame.name(element.name) == name)
        .unwrap_or_else(|| panic!("no {role:?} named {name:?} in the frame"));
    let min = element.corners.into_iter().reduce(Vec2::min).unwrap();
    let max = element.corners.into_iter().reduce(Vec2::max).unwrap();
    (element.id, [min.x, min.y, max.x - min.x, max.y - min.y])
}

#[test]
fn an_element_anchored_to_a_card_stays_on_it_while_it_flies() {
    let (start, cards) = before();
    let (flight, timings) = three_beats(&start, cards);
    let mut show = show();
    show.push(Box::new(start), Vec::new());
    show.push(Box::new(flight), timings);
    let land = Subject::Object { slot: cards.land };
    let mut layer = Layer::new();
    layer.show(Some(row().name("screen").child({
        let mut badge = text("Plains").padding(4.0);
        badge.anchor = Some(Anchor::Object(anchor_target(land), Vec2::new(0.5, 0.5)));
        badge
    })));
    layer.take_work();

    let mut frame = empty_frame();
    let mut centres = Vec::new();
    let mut now = 0;
    while now <= 600 * MS {
        let mut builder = FrameBuilder::new(
            &mut frame,
            Tier::Baseline,
            crate::test_data::data().card.size(),
        );
        show.frame(now, &mut builder);
        let card = builder.centre(ElementId(u32::from(cards.land.0)));
        layer.follow(|subject| spot_of(&builder, subject));
        let (layout_nodes, text_runs) = layer.take_work();
        assert_eq!((layout_nodes, text_runs), (0, 0), "no layout at {now}");
        layer.write(&mut builder, &show.table().camera().screen_plane(), true);
        let frame = builder.finish();
        let card = card.expect("the table draws the Plains");
        let [x, y, width, height] = find(frame, Role::Text, "Plains").1;
        let badge = Vec2::new(x + width / 2.0, y + height / 2.0);
        assert!(
            badge.distance(card) < 0.01,
            "{badge} off the card at {card}"
        );
        centres.push(card);
        now += 16 * MS;
    }
    let travelled = centres.first().unwrap().distance(*centres.last().unwrap());
    assert!(travelled > 100.0, "the Plains flew only {travelled} points");
}

#[test]
fn an_element_anchored_to_a_card_the_table_does_not_show_is_not_drawn() {
    let mut layer = Layer::new();
    layer.show(Some(row().name("screen").child({
        let mut badge = text("Gone");
        let slot = vellum_protocol::protocol::ObjectId(40);
        badge.anchor = Some(Anchor::Object(
            anchor_target(Subject::Object { slot }),
            Vec2::ZERO,
        ));
        badge
    })));
    let mut frame = Frame::with_capacity(64, 256, 4096);
    let mut builder = FrameBuilder::new(
        &mut frame,
        Tier::Baseline,
        crate::test_data::data().card.size(),
    );
    let table = Table::new(
        crate::test_data::data(),
        game_table::table::Window::default(),
    );
    // A line can register a hidden card's last box. A badge still needs a drawn card.
    builder.anchor_node(ElementId(40), Rect::default());
    layer.follow(|target| spot_of(&builder, target));
    layer.write(&mut builder, &table.camera().screen_plane(), true);
    let frame = builder.finish();
    assert!(
        !(frame.resolved.iter()).any(|element| frame.name(element.name) == "Gone"),
        "no element for a card that is not shown"
    );
    assert_eq!(layer.press_at(Vec2::ZERO, true), None);
}

#[test]
fn a_player_follower_moves_with_the_registered_life_node() {
    let mut layer = Layer::new();
    let mut badge = text("Life marker");
    let target = anchor_target(Subject::Player { player: Side::YOU });
    badge.anchor = Some(Anchor::Object(target, Vec2::splat(0.5)));
    layer.show(Some(row().child(badge)));
    layer.take_work();
    let table = Table::new(
        crate::test_data::data(),
        game_table::table::Window::default(),
    );
    let mut frame = empty_frame();
    for point in [Vec2::new(150.0, 260.0), Vec2::new(100.0, 180.0)] {
        let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, table.data().card.size());
        builder.anchor_node(
            HudAnchor::Life(Side::YOU).id(),
            Rect {
                x: point.x,
                y: point.y,
                ..Rect::default()
            },
        );
        layer.follow(|target| spot_of(&builder, target));
        assert_eq!(layer.take_work(), (0, 0));
        layer.write(&mut builder, &table.camera().screen_plane(), true);
        let [x, y, width, height] = find(builder.finish(), Role::Text, "Life marker").1;
        let badge = Vec2::new(x + width / 2.0, y + height / 2.0);
        assert!(
            badge.distance(point) < 0.01,
            "{badge} off the life anchor at {point}"
        );
    }
}

/// A key pressed with `modifiers`.
pub(super) fn key(code: KeyCode, modifiers: Modifiers) -> Input {
    Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers,
    }))
}

/// The index in `frame.resolved` of the element named `name`.
fn find_index(frame: &Frame, name: &str) -> usize {
    (frame.resolved.iter())
        .position(|element| frame.name(element.name) == name)
        .unwrap_or_else(|| panic!("no element named {name:?}"))
}

#[test]
fn tab_moves_the_focus_to_the_next_button_and_return_presses_it() {
    let mut client = client();
    client.handle(deciding(prompt("Pay {1}{U}")));
    client.frame(0);
    // Begin at the edge controls. Tab wraps to the table, and Shift+Tab returns
    // to the edge.
    let frame = client.frame(MS);
    let auto = frame.resolved[find_index(frame, "Auto Pay")];
    client.set_focus(auto.id, auto.place);
    client.show_focus();
    let edge = client.focus().unwrap().group;
    assert!(edge.is_some());
    client.handle(key(KeyCode::Tab, Modifiers::default()));
    assert_ne!(client.focus().unwrap().group, edge);
    client.handle(key(
        KeyCode::Tab,
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    ));
    assert_eq!(client.focus().unwrap().group, edge);

    let frame = client.frame(2 * MS);
    let cancel = frame.resolved[find_index(frame, "Cancel")];
    client.set_focus(cancel.id, cancel.place);
    let frame = client.frame(3 * MS);
    assert!(
        frame.resolved[find_index(frame, "Cancel")]
            .state
            .has(StateBits::FOCUSED)
    );
    client.handle(key(KeyCode::Enter, Modifiers::default()));
    assert_eq!(
        client.next_command(),
        Some(SessionCommand::Click(ClickRequest {
            decision: decision(),
            revision: 3,
            click: Click::Button {
                button: ButtonId::Decline
            },
        }))
    );
}

#[test]
fn cmd_b_and_ctrl_b_open_the_bug_report_on_the_mac() {
    let command = Modifiers {
        command: true,
        ..Modifiers::default()
    };
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    let opens = |platform: Option<bool>, modifiers: Modifiers| {
        let mut client = client();
        if let Some(mac) = platform {
            client.handle(Input::Device(DeviceInput::Platform { mac }));
        }
        client.handle(key(KeyCode::B, modifiers));
        // The report opens by freezing the table and asking the host for its picture.
        std::iter::from_fn(|| client.next_request()).any(|request| request == Request::FreezeFrame)
    };
    assert!(opens(None, command), "Cmd+B on the Mac");
    assert!(opens(None, control), "Ctrl+B on the Mac");
    assert!(opens(Some(false), control), "Ctrl+B elsewhere");
    assert!(!opens(Some(false), command));
    assert_eq!(
        Chord::parse("Cmd+Shift+L", true),
        Some(Chord {
            key: KeyCode::L,
            modifiers: Modifiers {
                shift: true,
                command: true,
                ..Modifiers::default()
            },
        })
    );
    assert_eq!(
        Chord::parse("Delete", true).map(|c| c.key),
        Some(KeyCode::Backspace)
    );
    assert_eq!(Chord::parse("Hyper+X", true), None);
}
