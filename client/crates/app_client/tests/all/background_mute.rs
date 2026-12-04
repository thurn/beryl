//! Mute in background: a window that loses focus mutes the sound when the setting is on, and
//! regaining focus restores the saved levels.

use app_client::command::Request;
use app_client::settings::Settings;
use app_client::{Client, Input};
use kit_ui::input::{Input as DeviceInput, Lifecycle};

fn client(mute_in_background: bool) -> Client {
    let mut client = Client::new(crate::test_data::data(), app_client::Config::LARGEST);
    let settings = Settings {
        mute_in_background,
        ..Settings::default()
    };
    client.handle(Input::Settings(settings));
    client
}

/// The `muted` flag of the last `Request::Audio` the client has asked for, and the levels
/// with it.
fn audio(client: &mut Client) -> Option<(u8, u8, u8, bool)> {
    std::iter::from_fn(|| client.next_request()).fold(None, |last, request| match request {
        Request::Audio {
            master,
            music,
            effects,
            muted,
        } => Some((master, music, effects, muted)),
        _ => last,
    })
}

fn focus(client: &mut Client, focused: bool) {
    client.handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Focused(
        focused,
    ))));
}

#[test]
fn losing_focus_mutes_and_regaining_it_restores_the_levels() {
    let mut client = client(true);
    let levels = Settings::default();
    audio(&mut client);
    focus(&mut client, false);
    assert_eq!(
        audio(&mut client),
        Some((levels.master, levels.music, levels.effects, true))
    );
    focus(&mut client, true);
    assert_eq!(
        audio(&mut client),
        Some((levels.master, levels.music, levels.effects, false))
    );
}

#[test]
fn with_the_setting_off_losing_focus_never_mutes() {
    let mut client = client(false);
    audio(&mut client);
    focus(&mut client, false);
    assert!(audio(&mut client).is_none_or(|(_, _, _, muted)| !muted));
}
