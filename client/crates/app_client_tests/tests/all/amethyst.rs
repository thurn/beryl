//! The frame checks see one resolved layout. These cases also need to drive
//! press and release separately, change input sources and inspect the return
//! position after the opener has been removed and mounted again.

use app_client::Input;
use app_client::driver::{OPEN, Page, Recording};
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

fn home() -> Page {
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
        assert!(focus.rect.y >= body.y - 1.0);
        assert!(focus.rect.y + focus.rect.height <= body.y + body.height + 1.0);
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
