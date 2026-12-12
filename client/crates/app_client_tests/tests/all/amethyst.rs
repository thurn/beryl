//! The frame checks see one resolved layout. These cases also need to drive
//! press and release separately, change input sources and inspect the return
//! position after the opener has been removed and mounted again.

use app_client::Input;
use app_client::driver::{Duration, OPEN, Page, Recording};
use app_client::settings::Settings;
use glam::Vec2;
use kit_frame::frame::{Role, StateBits};
use kit_ui::input::{
    Button, Input as Device, Insets, Key, KeyCode, KeyPhase, Lifecycle, Modifiers, Nav, PadButton,
    PadEvent, Pointer, PointerKind, PointerPhase, Size, Window,
};
use vellum_messages::Msg;
use vellum_protocol::AgentView;
use vellum_protocol::ipc::{FixtureMessage, LIST_AGENTS};
use vellum_protocol::protocol::Side;

pub(super) fn home() -> Page {
    let messages = vec![
        FixtureMessage::response(
            LIST_AGENTS,
            &vec![AgentView {
                name: "random".to_owned(),
                title: Msg::literal("Random"),
                description: Msg::literal("Random player"),
            }],
        ),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "amethyst".into(),
        },
    ];
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        Size {
            width: 1600.0,
            height: 900.0,
        },
    )
    .unwrap();
    page.still();
    page
}

fn focused(page: &mut Page, name: &str) {
    page.still();
    assert_eq!(page.client_mut().handoff()["focus"], name);
}

fn key(page: &mut Page, code: KeyCode, phase: KeyPhase) {
    page.give_input(Input::Device(Device::Key(Key {
        code,
        phase,
        modifiers: Modifiers::default(),
    })));
}

fn pointer(page: &mut Page, kind: PointerKind, phase: PointerPhase, position: Vec2) {
    page.give_input(Input::Device(Device::Pointer(Pointer {
        id: 0,
        kind,
        phase,
        position,
        button: Button::Primary,
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    })));
}

fn rotate(page: &mut Page) {
    page.resize(Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        safe_area: Insets::default(),
        scale: page.scale(),
        size_class: None,
    });
    page.still();
}

#[test]
fn arrows_and_controller_visit_the_four_actions_and_return_from_settings() {
    let mut page = home();
    focused(&mut page, "Single Player");
    page.key(KeyCode::ArrowDown);
    focused(&mut page, "Multiplayer");
    page.pad(PadEvent::Move(kit_ui::input::PadMove {
        stick: kit_ui::input::PadStick::DPad,
        direction: kit_ui::input::PadDirection::Down,
        phase: kit_ui::input::NavPhase::Down,
    }));
    focused(&mut page, "Settings");
    page.pad(PadEvent::Down(PadButton::South));
    page.find("button \"Settings\"");
    page.pad(PadEvent::Up(PadButton::South));
    page.still();
    assert!(page.try_find("button \"Single Player\"").is_err());
    page.pad(PadEvent::Down(PadButton::East));
    page.pad(PadEvent::Up(PadButton::East));
    focused(&mut page, "Settings");
    page.nav(Nav::Down);
    page.nav(Nav::Down);
    focused(&mut page, "About");
    page.key(KeyCode::Enter);
    focused(&mut page, "Developer Tools");
    rotate(&mut page);
    page.key(KeyCode::Escape);
    focused(&mut page, "About");
}

#[test]
fn unplug_blur_rotation_and_late_releases_do_not_confirm() {
    let mut page = home();
    page.pad(PadEvent::Down(PadButton::South));
    page.pad(PadEvent::Disconnected);
    page.pad(PadEvent::Up(PadButton::South));
    key(&mut page, KeyCode::Enter, KeyPhase::Down);
    key(&mut page, KeyCode::Enter, KeyPhase::Repeat);
    page.give_input(Input::Device(Device::Lifecycle(Lifecycle::Focused(false))));
    key(&mut page, KeyCode::Enter, KeyPhase::Up);
    page.give_input(Input::Device(Device::Lifecycle(Lifecycle::Focused(true))));
    focused(&mut page, "Single Player");
    page.pad(PadEvent::Down(PadButton::South));
    rotate(&mut page);
    page.pad(PadEvent::Up(PadButton::South));
    focused(&mut page, "Single Player");
    page.nav(Nav::Confirm);
    page.still();
    page.find("button \"Start\"");
}

#[test]
fn home_uses_rebound_actions_and_ignores_the_legacy_play_shortcut() {
    let mut page = home();
    let mut settings = Settings::default();
    settings
        .input
        .keyboard
        .insert("confirm".into(), Some("G".into()));
    settings
        .input
        .controller
        .insert("confirm".into(), Some("west".into()));
    page.give_input(Input::Settings(settings));
    page.key(KeyCode::Enter);
    page.pad(PadEvent::Down(PadButton::South));
    page.pad(PadEvent::Up(PadButton::South));
    focused(&mut page, "Single Player");
    page.key(KeyCode::G);
    page.still();
    page.find("button \"Start\"");
    page.nav(Nav::Cancel);
    page.still();
    page.pad(PadEvent::Down(PadButton::West));
    page.pad(PadEvent::Up(PadButton::West));
    page.still();
    page.find("button \"Start\"");
}

#[test]
fn a_parked_mouse_and_a_released_touch_leave_only_the_active_source_highlighted() {
    let mut page = home();
    let point = page.focus().0.unwrap().press;
    page.move_to(point);
    page.nav(Nav::Down);
    page.move_to(point);
    page.pad(PadEvent::Scroll(0.0));
    focused(&mut page, "Multiplayer");
    assert!(page.focus().1);
    let frame = page.frame();
    assert!(
        !frame
            .resolved
            .iter()
            .any(|node| node.role == Role::Button && node.state.has(StateBits::HOVERED))
    );
    pointer(&mut page, PointerKind::Touch, PointerPhase::Down, point);
    pointer(
        &mut page,
        PointerKind::Touch,
        PointerPhase::Move,
        Vec2::ZERO,
    );
    pointer(&mut page, PointerKind::Touch, PointerPhase::Up, point);
    page.still();
    page.find("button \"Single Player\"");
    assert!(!page.focus().1);
    let frame = page.frame();
    assert!(
        !frame
            .resolved
            .iter()
            .any(|node| node.role == Role::Button && node.state.has(StateBits::HOVERED))
    );
}

#[test]
fn a_popup_consumes_one_cancel_and_returns_to_its_field() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    page.press("button \"YOUR DECK\"");
    page.still();
    page.nav(Nav::Down);
    page.nav(Nav::Cancel);
    focused(&mut page, "YOUR DECK");
    page.nav(Nav::Cancel);
    focused(&mut page, "Single Player");
}

#[test]
fn short_pages_reveal_each_target_and_preserve_group_and_scroll_on_a_return() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    rotate(&mut page);
    for _ in 0..16 {
        let before = page.focus().0.unwrap().id;
        page.key(KeyCode::ArrowDown);
        page.still();
        let focus = page.focus().0.unwrap();
        let body = page.find("region \"menu body\"").rect();
        // The scroll fade occupies the last four points at either end.
        assert!(focus.rect.y >= body.y + 4.0);
        assert!(focus.rect.y + focus.rect.height <= body.y + body.height - 4.0);
        if before == focus.id {
            break;
        }
    }
    focused(&mut page, "Start");
    let start = page.focus().0.unwrap().rect;
    page.pad(PadEvent::Down(PadButton::Start));
    page.pad(PadEvent::Up(PadButton::Start));
    page.still();
    page.nav(Nav::Cancel);
    focused(&mut page, "Start");
    assert!((start.y - page.focus().0.unwrap().rect.y).abs() < 1.0);
    page.key(KeyCode::Tab);
    focused(&mut page, "close");
    page.pad(PadEvent::Down(PadButton::RightShoulder));
    assert_ne!(page.client_mut().handoff()["focus"], "close");
    page.key(KeyCode::PageDown);
    page.still();
    let focus = page.focus().0.unwrap();
    assert!(
        page.focus_targets()
            .iter()
            .any(|target| target.id == focus.id)
    );
}

// A frame check sees focus and selection but cannot tell what typed value
// Confirm would deliver, or whether cancel preserved the owner's choice.
#[test]
fn the_resolution_list_flips_above_the_field_and_confirms_the_focused_value() {
    use super::flat_layer::{edges, find, write_layer};
    use kit_ui::element::{Action, column};
    use kit_ui::layout::{Layer, Navigation};
    use kit_ui::widgets::{
        MenuRow,
        amethyst::{BODY, Card},
    };

    let window = Window {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        ..Window::default()
    };
    let card = Card::fit(window, false);
    let mut layer = Layer::new();
    layer.resize(window);
    let draw = |open: bool, saved: u8| {
        let rows = [100_u8, 85, 70, 50].map(|percent| {
            let mut option = MenuRow::new(&format!("{percent}%"));
            option.checked = percent == saved;
            option.action = Some(Action::new(percent));
            option
        });
        let field = card.dropdown(
            "Resolution",
            &format!("{saved}%"),
            open.then_some(rows.as_slice()),
            Action::new(true),
        );
        let body = card
            .body()
            .child(column().height(520.0).shrink(0.0))
            .child(card.row("Resolution", field));
        card.assemble(column().height(96.0), body, None)
    };
    let key = |code| Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    };
    let choose = |layer: &mut Layer| {
        let Navigation::Press(action) = layer.navigate(&key(KeyCode::Enter), true) else {
            panic!("the focused row has an action")
        };
        *action.downcast_ref::<u8>().unwrap()
    };
    layer.show(Some(draw(true, 100)));
    layer.show_focus(true);
    let frame = write_layer(&mut layer, true);
    let (_, top, _, bottom) = edges(&frame, find(&frame, Role::Region, BODY));
    let (left, field, _, _) = edges(&frame, find(&frame, Role::Button, "Resolution"));
    let (x, y, _, end) = edges(&frame, find(&frame, Role::List, "Resolution"));
    assert!((x - left).abs() < 0.1 && y >= top && end < bottom);
    assert!((field - end - 6.0).abs() < 0.1);
    assert_eq!(
        layer.navigate(&key(KeyCode::ArrowDown), true),
        Navigation::Moved
    );
    let frame = write_layer(&mut layer, true);
    let state = |label| frame.resolved[find(&frame, Role::MenuItem, label)].state;
    let rim = kit_base::tokens::color::AMETHYST_HEADING.map(u16::from);
    assert!(
        frame
            .draws
            .iter()
            .any(|draw| draw.uv == rim && draw.params[3] > 0.0)
    );
    assert!(state("100%").has(StateBits::SELECTED));
    assert!(!state("100%").has(StateBits::FOCUSED));
    assert!(state("85%").has(StateBits::FOCUSED));
    assert!(!state("85%").has(StateBits::SELECTED));
    assert!(layer.close_press(true).is_some());
    layer.show(Some(draw(false, 100)));
    layer.show(Some(draw(true, 100)));
    assert_eq!(choose(&mut layer), 100);
    layer.navigate(&key(KeyCode::ArrowDown), true);
    let value = choose(&mut layer);
    assert_eq!(value, 85);
    layer.show(Some(draw(false, value)));
    layer.show(Some(draw(true, value)));
    assert_eq!(choose(&mut layer), 85);
}

// The generic reachability checks cannot tell the effect of an adjacent
// target, or whether a row and its explanation share an action.
#[test]
fn a_help_target_never_toggles_its_neighbor() {
    use super::flat_layer::{centre, edges, find, write_layer};
    use kit_ui::element::column;
    use kit_ui::layout::Layer;
    use kit_ui::widgets::amethyst::{Card, checkbox, info, with_help};
    let window = Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        ..Window::default()
    };
    let mut layer = Layer::new();
    layer.resize(window);
    let card = Card::fit(window, true);
    let control = checkbox("Auto Choose Replacement Effects", true).on_press("toggle");
    let help = info("About Auto Choose", true).on_press("info");
    let body = card.body().child(with_help(
        control,
        help,
        Some("Automatically choose replacement effects."),
        false,
    ));
    layer.show(Some(card.assemble(column().height(64.0), body, None)));
    let frame = write_layer(&mut layer, true);
    let toggle = find(&frame, Role::Toggle, "Auto Choose Replacement Effects");
    let info = find(&frame, Role::Button, "About Auto Choose");
    let (left, top, right, bottom) = edges(&frame, info);
    assert!(right - left >= 40.0 && bottom - top >= 40.0);
    assert!(edges(&frame, toggle).2 <= left);
    for (index, expected) in [(toggle, "toggle"), (info, "info")] {
        let (_, action, enabled) = layer.press_at(centre(&frame, index), true).unwrap();
        assert!(enabled);
        assert_eq!(action.downcast_ref::<&str>(), Some(&expected));
    }
}

#[test]
fn a_compact_deck_list_reveals_every_row_and_returns_to_the_scrolled_field() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    rotate(&mut page);
    page.nav(Nav::Down);
    focused(&mut page, "YOUR DECK");
    page.nav(Nav::Down);
    focused(&mut page, "OPPONENT'S DECK");
    let opener = page.focus().0.unwrap().rect;
    page.nav(Nav::Confirm);
    page.still();
    let body = page.find("region \"menu body\"").rect();
    let count = 1 + vellum_protocol::DECKS
        .iter()
        .filter(|deck| deck.format.is_none() && !deck.shared)
        .count();
    assert!(count > 3);
    let mut seen = Vec::new();
    for _ in 0..=count {
        let focused = page.focus().0.unwrap();
        if seen.contains(&focused.id) {
            break;
        }
        seen.push(focused.id);
        assert!(focused.rect.y >= body.y - 1.0);
        assert!(focused.rect.y + focused.rect.height <= body.y + body.height + 1.0);
        page.nav(Nav::Down);
        page.still();
    }
    assert_eq!(seen.len(), count);
    page.nav(Nav::Cancel);
    focused(&mut page, "OPPONENT'S DECK");
    assert!((page.focus().0.unwrap().rect.y - opener.y).abs() < 1.0);
    page.nav(Nav::Confirm);
    page.still();
    pointer(
        &mut page,
        PointerKind::Touch,
        PointerPhase::Down,
        Vec2::ZERO,
    );
    pointer(&mut page, PointerKind::Touch, PointerPhase::Up, Vec2::ZERO);
    focused(&mut page, "OPPONENT'S DECK");
}

#[test]
fn a_vertical_swipe_on_effort_scrolls_without_changing_the_level() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    rotate(&mut page);
    for _ in 0..3 {
        page.nav(Nav::Down);
    }
    focused(&mut page, "AI effort");
    let slider = page.focus().0.unwrap().rect;
    let start = Vec2::new(
        slider.x + slider.width * 0.25,
        slider.y + slider.height / 2.0,
    );
    let before = page.client_mut().handoff()["start"]["effort"].clone();
    let up = start - Vec2::new(2.0, 50.0);
    for (phase, at) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, up),
        (PointerPhase::Up, up),
    ] {
        pointer(&mut page, PointerKind::Touch, phase, at);
    }
    page.still();
    assert_eq!(page.client_mut().handoff()["start"]["effort"], before);
    let slider = page.find("slider \"AI effort\"").rect();
    assert!(slider.y < start.y - 30.0);
    let start = Vec2::new(
        slider.x + slider.width / 2.0,
        slider.y + slider.height / 2.0,
    );
    let end = Vec2::new(slider.x + slider.width, start.y + 2.0);
    for (phase, at) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, end),
        (PointerPhase::Up, end),
    ] {
        pointer(&mut page, PointerKind::Touch, phase, at);
    }
    page.still();
    assert_eq!(page.client_mut().handoff()["start"]["effort"], 100);
    page.key(KeyCode::ArrowLeft);
    page.still();
    assert_eq!(page.client_mut().handoff()["start"]["effort"], 95);
}

#[test]
fn dragging_the_scrollbar_exposes_start_without_activating_a_control() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    rotate(&mut page);
    let body = page.find("region \"menu body\"").rect();
    let start = Vec2::new(body.x + body.width - 8.0, body.y + 11.0);
    let bottom = Vec2::new(start.x, body.y + body.height - 8.0);
    for (phase, point) in [
        (PointerPhase::Down, start),
        (PointerPhase::Move, bottom),
        (PointerPhase::Up, bottom),
    ] {
        pointer(&mut page, PointerKind::Mouse, phase, point);
    }
    page.still();
    let button = page.find("button \"Start\"").rect();
    assert!(button.y >= body.y && button.y + button.height <= body.y + body.height + 1.0);
    assert_eq!(page.client_mut().handoff()["start"]["fair"], true);
}

#[test]
fn reflow_preserves_the_active_seed_edit_and_reveals_the_field() {
    let mut page = home();
    page.nav(Nav::Confirm);
    page.still();
    page.press("button \"Advanced\"");
    page.still();
    page.type_text("field \"seed\"", "123");
    page.key(KeyCode::ArrowLeft);
    rotate(&mut page);
    focused(&mut page, "seed");
    let body = page.find("region \"menu body\"").rect();
    let field = page.find("field \"seed\"").rect();
    assert!(field.y >= body.y && field.y + field.height <= body.y + body.height + 1.0);
    page.key(KeyCode::Backspace);
    page.still();
    assert_eq!(page.field("seed").text, "13");
    assert_eq!(page.client_mut().handoff()["start"]["seed"], "13");
}

#[test]
fn interrupted_pressure_keeps_the_velocity_and_hit_rectangle() {
    let mut page = home();
    let first = page.focus().0.unwrap();
    let initial = page
        .frame()
        .menu_faces
        .iter()
        .find(|face| face.id == first.id)
        .unwrap()
        .rect;
    let elevation = |page: &mut Page| {
        assert_eq!(page.focus().0.unwrap().rect, first.rect);
        let face = page
            .frame()
            .menu_faces
            .iter()
            .find(|face| face.id == first.id)
            .unwrap();
        assert_eq!(face.rect, initial);
        face.elevation
    };
    page.move_to(first.press);
    page.step(Duration::from_millis(150));
    let high = elevation(&mut page);
    pointer(
        &mut page,
        PointerKind::Mouse,
        PointerPhase::Down,
        first.press,
    );
    assert_eq!(elevation(&mut page).to_bits(), high.to_bits());
    page.step(Duration::from_millis(15));
    let descending = elevation(&mut page);
    assert!(descending < high && descending > high - 2.0);
    page.move_to(Vec2::ZERO);
    assert_eq!(elevation(&mut page).to_bits(), descending.to_bits());
    page.step(Duration::from_millis(1));
    assert!(
        elevation(&mut page) < descending,
        "carried the downward velocity"
    );
    pointer(&mut page, PointerKind::Mouse, PointerPhase::Up, Vec2::ZERO);
    pointer(
        &mut page,
        PointerKind::Mouse,
        PointerPhase::Down,
        first.press,
    );
    page.step(Duration::from_millis(80));
    assert!((elevation(&mut page) - (high - 2.0)).abs() < 0.01);
    pointer(&mut page, PointerKind::Mouse, PointerPhase::Up, first.press);
    page.still();
    page.find("button \"Start\"");
}

#[test]
fn the_light_follows_the_pointer_then_centers_on_the_keyboard_target() {
    let mut page = home();
    let first = page.focus().0.unwrap();
    page.move_to(first.press);
    page.step(Duration::from_millis(150));
    let end = first.press + Vec2::X * 100.0;
    page.move_to(end);
    page.step(Duration::from_millis(12));
    let moving = page.frame().menu_light.unwrap();
    assert!(moving.position.x > first.press.x && moving.position.x < end.x);
    page.step(Duration::from_millis(40));
    assert_eq!(page.frame().menu_light.unwrap().position, end);
    page.nav(Nav::Down);
    page.step(Duration::from_millis(100));
    let next = page.focus().0.unwrap();
    assert_ne!(next.id, first.id);
    assert!(
        page.frame()
            .menu_light
            .unwrap()
            .position
            .distance(next.press)
            < 1.0
    );
}

#[test]
fn a_page_exchange_keeps_one_panel_and_only_the_incoming_page_takes_input() {
    let mut page = home();
    let panel = page.frame().menu_faces[0].clone();
    page.press("button \"About\"");
    page.step(Duration::from_millis(75));
    let frame = page.frame();
    assert_eq!(frame.menu_faces[0].id, panel.id);
    assert_eq!(frame.menu_faces[0].rect, panel.rect);
    assert_eq!(
        frame.menu_faces[0].opacity.to_bits(),
        panel.opacity.to_bits()
    );
    let old = frame
        .resolved
        .iter()
        .find(|node| frame.name(node.name) == "Single Player")
        .unwrap();
    assert!(!old.interactive && old.opacity > 0.0 && old.opacity < 1.0);
    let new = frame
        .resolved
        .iter()
        .find(|node| frame.name(node.name) == "Developer Tools")
        .unwrap();
    assert!(new.interactive && new.opacity > 0.0 && new.opacity < 1.0);
    page.nav(Nav::Cancel);
    page.step(Duration::from_millis(201));
    assert!(page.try_find("button \"Developer Tools\"").is_err());
    focused(&mut page, "About");
}

// Frame checks can see the exit and its hint but cannot observe whether a
// repeated key produced a second platform request.
#[test]
fn the_exit_belongs_to_its_own_group_and_quits_once_on_release() {
    use app_client::command::Request;

    let mut page = home();
    let exit = page.find("button \"Quit Game\"").rect();
    assert!(exit.x > 1500.0 && exit.y >= 29.0);
    assert!((exit.width - 54.0).abs() < 1.0);
    let action = page.find("button \"Single Player\"").rect();
    assert!((action.width - 398.0).abs() <= 2.0);
    assert!((action.height - 71.0).abs() <= 1.0);
    let next = page.find("button \"Multiplayer\"").rect();
    assert!((next.y - action.y - action.height - 24.0).abs() <= 1.0);
    for _ in 0..5 {
        page.nav(Nav::Down);
    }
    focused(&mut page, "About");
    page.key(KeyCode::Tab);
    focused(&mut page, "Quit Game");
    page.find("text \"tooltip Quit Game\"");
    page.pad(PadEvent::Down(PadButton::RightShoulder));
    page.pad(PadEvent::Up(PadButton::RightShoulder));
    focused(&mut page, "Single Player");
    assert!(page.try_find("text \"tooltip Quit Game\"").is_err());
    page.move_to(Vec2::new(exit.x + 20.0, exit.y + 20.0));
    page.still();
    page.find("text \"tooltip Quit Game\"");
    page.key(KeyCode::Tab);
    focused(&mut page, "Quit Game");
    key(&mut page, KeyCode::Enter, KeyPhase::Down);
    key(&mut page, KeyCode::Enter, KeyPhase::Repeat);
    assert!(!page.client_mut().quit_pending());
    key(&mut page, KeyCode::Enter, KeyPhase::Up);
    key(&mut page, KeyCode::Enter, KeyPhase::Up);
    assert_eq!(
        std::iter::from_fn(|| page.next_request())
            .filter(|request| *request == Request::Quit)
            .count(),
        1
    );
}
