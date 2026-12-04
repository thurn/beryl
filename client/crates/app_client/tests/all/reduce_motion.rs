//! The Reduce Motion setting and the operating system's preference that the host sends: System
//! follows the host, On and Off ignore it, and the frame builders see the result.

use app_client::Input;
use app_client::settings::{ReduceMotion, Setting, Settings};
use app_screens::screens::settings::Message as SettingsMessage;
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;

use super::flat_layer::client;

#[test]
fn each_setting_with_each_host_preference_gives_the_expected_motion() {
    let cases = [
        (ReduceMotion::System, false, false),
        (ReduceMotion::System, true, true),
        (ReduceMotion::On, false, true),
        (ReduceMotion::On, true, true),
        (ReduceMotion::Off, false, false),
        (ReduceMotion::Off, true, false),
    ];
    for (setting, system, expected) in cases {
        // The saved settings arrive before the host's preference.
        let mut loaded = client();
        loaded.handle(Input::Settings(Settings {
            reduce_motion: setting,
            ..Settings::default()
        }));
        loaded.handle(Input::Device(DeviceInput::ReduceMotion(system)));
        let reduced = loaded.frame(1).reduced_motion();
        assert_eq!(reduced, expected, "{setting:?} with the system at {system}");

        // The host's preference arrives first, and the player then picks the setting.
        let mut picked = client();
        picked.handle(Input::Device(DeviceInput::ReduceMotion(system)));
        picked.dispatch(&Action::new(SettingsMessage::Change(
            Setting::ReduceMotion(setting),
        )));
        let reduced = picked.frame(1).reduced_motion();
        assert_eq!(
            reduced, expected,
            "{setting:?} picked with the system at {system}"
        );
    }
}

#[test]
fn a_change_of_the_system_preference_reaches_the_next_frame() {
    let mut client = client();
    assert!(!client.frame(1).reduced_motion());
    client.handle(Input::Device(DeviceInput::ReduceMotion(true)));
    assert!(client.frame(2).reduced_motion());
    client.handle(Input::Device(DeviceInput::ReduceMotion(false)));
    assert!(!client.frame(3).reduced_motion());
}
