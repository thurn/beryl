//! Navigation actions and controller events reach the client: the `Page` driver gives them as
//! a `nav` or `pad` action line does, and the client keeps the last one it took.

use app_client::driver::{Action, Page, Recording};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Nav, NavEvent, NavPhase, PadButton, PadEvent, Size};
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::Side;
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

fn sample_table() -> Page {
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    let recording = Recording(vec![FixtureMessage::game_update(&view.update())]);
    let size = Size {
        width: 1600.0,
        height: 900.0,
    };
    let mut page = Page::new(crate::test_data::data(), recording.into(), Side::YOU, size).unwrap();
    page.still();
    page
}

#[test]
fn a_navigation_action_reaches_the_client() {
    let mut page = sample_table();
    assert_eq!(page.last_nav_input(), None);
    page.nav(Nav::Group(2));
    // The action is pressed and then released, so its release is the last event taken.
    assert_eq!(
        page.last_nav_input(),
        Some(&DeviceInput::Nav(NavEvent {
            action: Nav::Group(2),
            phase: NavPhase::Up,
        }))
    );
    page.act(&"nav confirm".parse::<Action>().unwrap());
    assert_eq!(
        page.last_nav_input(),
        Some(&DeviceInput::Nav(NavEvent {
            action: Nav::Confirm,
            phase: NavPhase::Up,
        }))
    );
}

#[test]
fn a_controller_event_reaches_the_client() {
    let mut page = sample_table();
    page.act(&"pad south down".parse::<Action>().unwrap());
    assert_eq!(
        page.last_nav_input(),
        Some(&DeviceInput::Pad(PadEvent::Down(PadButton::South)))
    );
    page.pad(PadEvent::Disconnected);
    assert_eq!(
        page.last_nav_input(),
        Some(&DeviceInput::Pad(PadEvent::Disconnected))
    );
}
