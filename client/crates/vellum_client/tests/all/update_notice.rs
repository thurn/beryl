//! The update notice in the corner of the start screen: "Updating" with a turning spinner while
//! an update is on its way (`Input::Updating`), and "Updated to v412" for ten seconds after the
//! app switched to a newer version (`Input::Updated`), on no sheet, and otherwise the running
//! version's release number (`Input::Version`).

use app_client::{Client, Input};
use kit_frame::frame::Wake;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers};

use crate::swap::{SEC, client_on_start};

/// Whether the frame at `clock` draws an element named `name`.
fn shows(client: &mut Client, clock: u64, name: &str) -> bool {
    let frame = client.frame(clock);
    (frame.resolved.iter()).any(|element| frame.name(element.name) == name)
}

fn key(code: KeyCode, command: bool) -> Input {
    Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers {
            command,
            ..Modifiers::default()
        },
    }))
}

#[test]
fn the_start_screen_says_updating_while_an_update_is_on_its_way_and_no_sheet_covers_it() {
    let mut client = client_on_start();
    assert!(!shows(&mut client, 0, "Updating"));

    client.handle(Input::Updating(true));
    assert!(shows(&mut client, SEC, "Updating"));
    assert!(shows(&mut client, SEC, "update notice"));
    // The spinner turns, so the display paints the next frame at once, but nothing waits on it.
    assert_eq!(client.display_wake(), Wake::Now);
    assert_ne!(client.wake(), Wake::Now);

    client.handle(key(KeyCode::B, true));
    assert!(client.sheet_open());
    assert!(!shows(&mut client, 2 * SEC, "Updating"));
    client.handle(key(KeyCode::Escape, false));
    assert!(shows(&mut client, 3 * SEC, "Updating"));

    client.handle(Input::Updating(false));
    assert!(!shows(&mut client, 4 * SEC, "update notice"));
}

#[test]
fn the_start_screen_says_which_version_it_updated_to_for_ten_seconds() {
    let mut client = client_on_start();
    client.handle(Input::Updated(412));
    assert!(shows(&mut client, SEC, "Updated to v412"));
    assert_eq!(client.wake(), Wake::At(11 * SEC));
    assert!(shows(&mut client, 11 * SEC - 1, "Updated to v412"));
    // After that the corner keeps only the version's number.
    assert!(!shows(&mut client, 11 * SEC, "Updated to v412"));
    assert!(shows(&mut client, 20 * SEC, "v412"));
}

#[test]
fn the_start_screen_shows_the_running_version_when_no_update_notice_does() {
    let mut client = client_on_start();
    assert!(!shows(&mut client, 0, "update notice"));
    client.handle(Input::Version(5));
    assert!(shows(&mut client, SEC, "v5"));

    client.handle(Input::Updating(true));
    assert!(shows(&mut client, 2 * SEC, "Updating"));
    assert!(!shows(&mut client, 2 * SEC, "v5"));
    client.handle(Input::Updating(false));
    assert!(shows(&mut client, 3 * SEC, "v5"));

    client.handle(Input::Updated(6));
    assert!(shows(&mut client, 4 * SEC, "Updated to v6"));
    assert!(shows(&mut client, 14 * SEC, "v6"));

    client.handle(key(KeyCode::B, true));
    assert!(!shows(&mut client, 15 * SEC, "v6"));
}
