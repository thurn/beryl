//! The host must receive the same settings after a reload. The frame
//! checks can inspect visible rows but cannot observe those requests.

use super::{focused, home, page, saved};
use app_client::Input;
use app_client::driver::Page;
use app_client::settings::{Locale, Settings};
use kit_ui::input::{Input as Device, KeyCode, Nav, Size, Window};

fn audio(page: &mut Page) {
    for _ in 0..3 {
        page.key(KeyCode::Tab);
    }
    focused(page, "Master");
}

fn language(page: &mut Page) {
    audio(page);
    page.key(KeyCode::Tab);
    focused(page, "Language");
}

#[test]
fn five_point_adjustments_survive_mute_reload_and_unmute() {
    let mut original = page();
    audio(&mut original);
    original.key(KeyCode::ArrowLeft);
    original.nav(Nav::Down);
    focused(&mut original, "Music");
    original.nav(Nav::Right);
    original.nav(Nav::Down);
    focused(&mut original, "Effects");
    original.nav(Nav::Left);
    original.nav(Nav::Down);
    focused(&mut original, "Mute");
    original.nav(Nav::Confirm);
    let settings = saved(&mut original).unwrap();
    assert!(settings.muted && settings.mute_in_background);
    assert_eq!(
        (settings.master, settings.music, settings.effects),
        (95, 40, 65)
    );
    let mut reloaded = home();
    reloaded.give_input(Input::Settings(settings));
    reloaded.nav(Nav::Down);
    reloaded.nav(Nav::Down);
    reloaded.nav(Nav::Confirm);
    focused(&mut reloaded, "Auto Tap");
    audio(&mut reloaded);
    for _ in 0..3 {
        reloaded.nav(Nav::Down);
    }
    reloaded.nav(Nav::Confirm);
    let unmuted = saved(&mut reloaded).unwrap();
    assert!(!unmuted.muted);
    assert_eq!(
        (unmuted.master, unmuted.music, unmuted.effects),
        (95, 40, 65)
    );
    reloaded.nav(Nav::Down);
    focused(&mut reloaded, "Mute in background");
    reloaded.nav(Nav::Confirm);
    assert!(!saved(&mut reloaded).unwrap().mute_in_background);
}

#[test]
fn language_remains_in_view_after_a_choice_overrides_the_system_language() {
    let mut page = page();
    page.give_input(Input::Device(Device::Language("fr-CA".to_owned())));
    language(&mut page);
    let before = page.focus().0.unwrap().rect;
    page.nav(Nav::Confirm);
    focused(&mut page, "Français");
    page.nav(Nav::Down);
    page.nav(Nav::Cancel);
    focused(&mut page, "Language");
    assert!(saved(&mut page).is_none());
    page.nav(Nav::Confirm);
    page.nav(Nav::Down);
    focused(&mut page, "Italiano");
    page.nav(Nav::Confirm);
    focused(&mut page, "Language");
    assert!((page.focus().0.unwrap().rect.y - before.y).abs() < 1.0);
    assert_eq!(saved(&mut page).unwrap().locale, Some(Locale::Italian));
    page.give_input(Input::Device(Device::Language("de".to_owned())));
    page.nav(Nav::Confirm);
    focused(&mut page, "Italiano");
}

#[test]
fn reporting_choices_are_independent_and_do_not_choose_a_locale() {
    let mut page = page();
    language(&mut page);
    page.nav(Nav::Down);
    focused(&mut page, "Send crash reports");
    page.nav(Nav::Confirm);
    let crashes = saved(&mut page).unwrap();
    assert!(crashes.collect_crash_reports && !crashes.collect_gameplay_logs);
    page.nav(Nav::Down);
    focused(&mut page, "Send gameplay logs");
    page.nav(Nav::Confirm);
    let both = saved(&mut page).unwrap();
    assert!(both.collect_crash_reports && both.collect_gameplay_logs);
    assert_eq!(both.locale, None);
    assert_eq!(
        both.analytics_answered,
        Settings::default().analytics_answered
    );
}

#[test]
fn compact_settings_leave_out_host_only_choices() {
    let mut page = page();
    page.resize(Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        ..Window::default()
    });
    page.still();
    audio(&mut page);
    for _ in 0..3 {
        page.nav(Nav::Down);
    }
    focused(&mut page, "Mute");
    page.nav(Nav::Down);
    focused(&mut page, "Language");
    for row in [
        "Mute in background",
        "Full Screen",
        "FPS Limit",
        "Resolution",
    ] {
        let frame = page.frame();
        assert!(
            !frame
                .resolved
                .iter()
                .any(|node| frame.name(node.name) == row)
        );
    }
}
