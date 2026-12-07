//! The Locale default from the host's system language: a supported language tag chooses that
//! locale when no Locale is saved, an unsupported tag falls back to English, and a saved choice
//! is never replaced.

use app_client::Input;
use app_client::command::Request;
use app_client::settings::{Locale, Setting, Settings};
use app_screens::screens::settings::Message as SettingsMessage;
use kit_ui::element::Action;
use kit_ui::input::Input as DeviceInput;

use super::flat_layer::client;

#[test]
fn system_language_picks_the_default_locale_when_none_is_saved() {
    for (tag, expected) in [
        ("fr-CA", Locale::French),
        ("ja", Locale::Japanese),
        ("pt-BR", Locale::English),
    ] {
        let mut client = client();
        client.handle(Input::Device(DeviceInput::Language(tag.to_owned())));
        assert_eq!(client.locale(), expected, "tag {tag:?}");
    }
}

#[test]
fn a_saved_locale_is_not_replaced_by_the_system_language() {
    // Saved settings arrive before the host's language.
    let mut loaded_first = client();
    loaded_first.handle(Input::Settings(Settings {
        locale: Some(Locale::German),
        ..Settings::default()
    }));
    loaded_first.handle(Input::Device(DeviceInput::Language("fr-CA".to_owned())));
    assert_eq!(loaded_first.locale(), Locale::German);

    // The host's language arrives before the saved settings.
    let mut language_first = client();
    language_first.handle(Input::Device(DeviceInput::Language("fr-CA".to_owned())));
    assert_eq!(language_first.locale(), Locale::French);
    language_first.handle(Input::Settings(Settings {
        locale: Some(Locale::Italian),
        ..Settings::default()
    }));
    assert_eq!(language_first.locale(), Locale::Italian);

    // Saved settings with no locale keep the host's language.
    let mut legacy = client();
    legacy.handle(Input::Device(DeviceInput::Language("ja".to_owned())));
    legacy.handle(Input::Settings(Settings::default()));
    assert_eq!(legacy.locale(), Locale::Japanese);
}

#[test]
fn picking_a_locale_saves_it_and_ignores_later_system_languages() {
    let mut client = client();
    client.handle(Input::Device(DeviceInput::Language("fr-CA".to_owned())));
    assert_eq!(client.locale(), Locale::French);

    client.dispatch(&Action::new(SettingsMessage::Change(Setting::Locale(
        Locale::Spanish,
    ))));
    let saved = std::iter::from_fn(|| client.next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings.locale),
            _ => None,
        })
        .last();
    assert_eq!(saved, Some(Some(Locale::Spanish)));

    client.handle(Input::Device(DeviceInput::Language("ja".to_owned())));
    assert_eq!(client.locale(), Locale::Spanish);
}
