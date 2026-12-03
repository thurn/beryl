//! The settings file: what is written reads back the same.

use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, Overrides, ReduceMotion, RenderScale, Setting, Settings,
    WindowMode, WindowSize,
};
use beryl_client::settings;
use game_manual::manual::commands;

#[test]
fn settings_written_read_back_equal() {
    let dir = std::env::temp_dir().join(format!("beryl-client-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(settings::load(&dir), Ok(None));
    let mut changed = Settings::default();
    changed.apply(Setting::Music(12));
    changed.apply(Setting::Effects(99));
    changed.apply(Setting::Muted(true));
    changed.apply(Setting::FullControl(true));
    changed.apply(Setting::Graphics(Graphics::Enhanced));
    changed.apply(Setting::FpsMonitor(true));
    for setting in [
        Setting::Master(55),
        Setting::MuteInBackground(false),
        Setting::AutoTap(false),
        Setting::AutoOrder(false),
        Setting::AutoReplacement(false),
        Setting::Locale(Locale::Japanese),
        Setting::CollectCrashReports(true),
        Setting::CollectGameplayLogs(true),
        Setting::FpsLimit(FpsLimit::Thirty),
        Setting::WindowMode(WindowMode::Windowed),
        Setting::RenderScale(RenderScale::Percent70),
        Setting::WindowSize(WindowSize::Custom(1111, 777)),
        Setting::FontScale(FontScale::Percent130),
        Setting::ReduceMotion(ReduceMotion::On),
        Setting::Colourblind(true),
    ] {
        changed.apply(setting);
    }
    // Applying a level turns the sound back on, so mute it again.
    changed.apply(Setting::Muted(true));
    changed.analytics_answered = true;
    changed.effort = Some(7);
    changed.calibrated_effort = Some(5);
    changed.calibrated_brand = Some("Apple M4 Max".to_owned());
    changed.calibrated_cores = Some(16);
    assert_ne!(changed.screen(), Settings::default().screen());
    // A new key bound to Draw, then Untap all's key bound to Draw, which leaves Untap all with
    // none: both kinds of entry are saved.
    let (_, draw) = commands::command("library.draw").unwrap();
    changed.bindings.bind(draw, "Cmd+Shift+F9", true);
    let (_, untap) = commands::command("table.untap_all").unwrap();
    let own = untap.key.unwrap().mac;
    changed.bindings.bind(draw, own, true);
    // An action's key and button, one taken from another action, and an action of a later
    // version that this one does not know.
    changed
        .input
        .keyboard
        .insert("inspect".to_owned(), Some("F2".to_owned()));
    changed
        .input
        .keyboard
        .insert("a_later_action".to_owned(), None);
    changed
        .input
        .controller
        .insert("cancel".to_owned(), Some("start".to_owned()));
    settings::save(&dir, changed.clone()).unwrap();
    assert_eq!(settings::load(&dir), Ok(Some(changed)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn legacy_settings_take_every_later_default() {
    let dir = std::env::temp_dir().join(format!("beryl-client-graphics-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(settings::FILE), r#"{"music": 20}"#).unwrap();
    let loaded = settings::load(&dir).unwrap().unwrap();
    assert_eq!(loaded.music, 20);
    assert_eq!(loaded.graphics, Graphics::Automatic);
    assert!(!loaded.fps_monitor);
    // Every field the file lacks takes its default, the three automatic choices among them.
    assert_eq!(
        loaded,
        Settings {
            music: 20,
            ..Settings::default()
        }
    );
    assert!(loaded.stops.auto_tap && loaded.stops.auto_order && loaded.stops.auto_replacement);
    assert_eq!(loaded.master, 100);
    assert!(loaded.mute_in_background);
    assert_eq!(loaded.locale, Locale::English);
    assert!(!loaded.collect_crash_reports && !loaded.collect_gameplay_logs);
    assert!(!loaded.analytics_answered);
    assert_eq!(loaded.fps_limit, FpsLimit::Display);
    assert_eq!(loaded.window_mode, WindowMode::Fullscreen);
    assert_eq!(loaded.render_scale, RenderScale::Full);
    assert_eq!(loaded.window_size, WindowSize::Hd720);
    assert_eq!(loaded.font_scale, FontScale::Normal);
    assert_eq!(loaded.reduce_motion, ReduceMotion::System);
    assert!(!loaded.colourblind);
    assert_eq!(loaded.input, Overrides::default());
    assert_eq!(loaded.effort, None);
    assert_eq!(
        (
            loaded.calibrated_effort,
            loaded.calibrated_brand,
            loaded.calibrated_cores
        ),
        (None, None, None)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_stops_of_an_older_file_keep_every_automatic_choice_on() {
    let dir = std::env::temp_dir().join(format!("beryl-client-stops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(settings::FILE),
        r#"{"stops": {"fullControl": true, "yours": [], "theirs": []}, "graphics": "baseline"}"#,
    )
    .unwrap();
    let loaded = settings::load(&dir).unwrap().unwrap();
    assert!(loaded.stops.full_control);
    assert!(loaded.stops.auto_tap && loaded.stops.auto_order && loaded.stops.auto_replacement);
    assert_eq!(loaded.graphics, Graphics::Baseline);
    let _ = std::fs::remove_dir_all(&dir);
}
