//! The settings file: what is written reads back the same, an older or newer file keeps every
//! value, and a file that does not read falls back on its backup.

use std::path::PathBuf;

use app_client::settings::{
    FontScale, FpsLimit, Graphics, Locale, Overrides, ReduceMotion, RenderScale, Setting, Settings,
    WindowMode, WindowSize,
};
use game_manual::manual::{bindings::Bindings, commands};
use serde_json::{Value, json};
use vellum_client::settings::{self, Loaded, Saver, Unknown};

#[test]
fn settings_written_read_back_equal() {
    let dir = std::env::temp_dir().join(format!("vellum-client-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(settings::load(&dir), Loaded::default());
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
    let mut bindings = Bindings::from_input(&changed.input);
    bindings.bind(draw, "Cmd+Shift+F9", true);
    let (_, untap) = commands::command("table.untap_all").unwrap();
    let own = untap.key.unwrap().mac;
    bindings.bind(draw, own, true);
    changed.input = bindings.into_input();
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
    settings::save(&dir, changed.clone(), &Unknown::new()).unwrap();
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(settings::FILE)).unwrap()).unwrap();
    assert_eq!(written["version"], json!(settings::VERSION));
    let loaded = settings::load(&dir);
    assert_eq!(loaded.settings, Some(changed));
    assert_eq!(loaded.problem, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn legacy_settings_take_every_later_default() {
    let dir = std::env::temp_dir().join(format!("vellum-client-graphics-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(settings::FILE), r#"{"music": 20}"#).unwrap();
    let loaded = settings::load(&dir).settings.unwrap();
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
    assert_eq!(loaded.locale, None);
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
    let dir = std::env::temp_dir().join(format!("vellum-client-stops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(settings::FILE),
        r#"{"stops": {"fullControl": true, "yours": [], "theirs": []}, "graphics": "baseline"}"#,
    )
    .unwrap();
    let loaded = settings::load(&dir).settings.unwrap();
    assert!(loaded.stops.full_control);
    assert!(loaded.stops.auto_tap && loaded.stops.auto_order && loaded.stops.auto_replacement);
    assert_eq!(loaded.graphics, Graphics::Baseline);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An empty folder of its own for one test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vellum-client-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn migrate_gives_an_unversioned_file_the_version_and_keeps_every_value() {
    let old =
        json!({"music": 20, "graphics": "baseline", "input": {"keyboard": {"inspect": "F2"}}});
    let mut expected = old.clone();
    expected["version"] = json!(settings::VERSION);
    assert_eq!(settings::migrate(old), Ok(expected));
    let later = json!({"version": settings::VERSION + 1, "music": 20});
    assert_eq!(settings::migrate(later.clone()), Ok(later));
    assert!(settings::migrate(json!([1, 2])).is_err());
}

#[test]
fn an_unversioned_file_keeps_every_old_value_and_is_rewritten_at_the_current_version() {
    let dir = folder("unversioned");
    std::fs::write(
        dir.join(settings::FILE),
        r#"{"master": 40, "music": 20, "muted": true, "graphics": "baseline", "window_size": "1111x777", "effort": 3}"#,
    )
    .unwrap();
    let loaded = settings::load(&dir);
    let read = loaded.settings.clone().unwrap();
    assert_eq!((read.master, read.music, read.muted), (40, 20, true));
    assert_eq!(read.graphics, Graphics::Baseline);
    assert_eq!(read.window_size, WindowSize::Custom(1111, 777));
    assert_eq!(read.effort, Some(3));
    assert_eq!(loaded.unknown, Unknown::new());
    settings::save(&dir, read.clone(), &loaded.unknown).unwrap();
    let text = std::fs::read_to_string(dir.join(settings::FILE)).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap()["version"],
        json!(settings::VERSION)
    );
    assert_eq!(settings::load(&dir).settings, Some(read));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_read_is_set_aside_and_its_backup_applies() {
    let dir = folder("garbage");
    let mut changed = Settings::default();
    changed.apply(Setting::Music(12));
    settings::save(&dir, changed.clone(), &Unknown::new()).unwrap();
    // The load that reads the file backs it up.
    assert_eq!(settings::load(&dir).settings, Some(changed.clone()));
    std::fs::write(dir.join(settings::UNREADABLE), "an older unreadable file").unwrap();
    std::fs::write(dir.join(settings::FILE), "{\"music\": 1").unwrap();
    let loaded = settings::load(&dir);
    assert_eq!(loaded.settings, Some(changed.clone()));
    assert!(loaded.problem.is_some());
    assert!(!dir.join(settings::FILE).exists());
    // A restart before any change was saved still starts from the backup.
    assert_eq!(settings::load(&dir).settings, Some(changed.clone()));
    settings::save(&dir, changed, &loaded.unknown).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join(settings::UNREADABLE)).unwrap(),
        "an older unreadable file"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(format!("{}.1", settings::UNREADABLE))).unwrap(),
        "{\"music\": 1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_does_not_read_with_no_backup_gives_the_defaults() {
    let dir = folder("no-backup");
    // An empty file, as a power loss may leave.
    std::fs::write(dir.join(settings::FILE), "").unwrap();
    let loaded = settings::load(&dir);
    assert_eq!(loaded.settings, None);
    assert!(loaded.problem.is_some());
    assert!(dir.join(settings::UNREADABLE).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_backup_is_written_only_from_a_file_that_reads() {
    let dir = folder("backup");
    std::fs::write(dir.join(settings::FILE), r#"{"music": 20}"#).unwrap();
    assert_eq!(settings::load(&dir).problem, None);
    let backup = std::fs::read_to_string(dir.join(settings::BACKUP)).unwrap();
    assert_eq!(backup, r#"{"music": 20}"#);
    // A file whose known field has the wrong shape does not read, and leaves the backup alone.
    std::fs::write(dir.join(settings::FILE), r#"{"music": "loud"}"#).unwrap();
    let loaded = settings::load(&dir);
    assert!(loaded.problem.is_some());
    assert_eq!(loaded.settings.map(|read| read.music), Some(20));
    assert_eq!(
        std::fs::read_to_string(dir.join(settings::BACKUP)).unwrap(),
        backup
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_interrupted_backup_write_leaves_the_previous_backup() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let old = br#"{"music": 20}"#;
    let new = br#"{"music": 40}"#;
    std::fs::write(dir.join(settings::BACKUP), old).unwrap();
    std::fs::write(dir.join(settings::FILE), new).unwrap();
    let partial = dir.join(format!("{}.partial", settings::BACKUP));
    std::fs::create_dir(&partial).unwrap();

    assert_eq!(settings::load(dir).settings.unwrap().music, 40);
    assert_eq!(std::fs::read(dir.join(settings::BACKUP)).unwrap(), old);

    std::fs::remove_dir(&partial).unwrap();
    assert_eq!(settings::load(dir).settings.unwrap().music, 40);
    assert_eq!(std::fs::read(dir.join(settings::BACKUP)).unwrap(), new);
}

#[test]
fn settings_with_invalid_utf8_are_recovered_and_kept_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let damaged = b"{\"music\": \"\xff\"}";
    std::fs::write(dir.join(settings::FILE), damaged).unwrap();
    std::fs::write(dir.join(settings::BACKUP), br#"{"music": 20}"#).unwrap();

    let (loaded, saver) = Saver::open(dir.to_path_buf(), |error| panic!("{error}"));
    assert!(loaded.problem.is_some());
    let mut read = loaded.settings.unwrap();
    assert_eq!(read.music, 20);
    read.apply(Setting::Music(40));
    saver.save(read);
    drop(saver);

    assert_eq!(settings::load(dir).settings.unwrap().music, 40);
    assert_eq!(
        std::fs::read(dir.join(settings::UNREADABLE)).unwrap(),
        damaged
    );
}

#[test]
fn legacy_shortcuts_without_an_input_field_survive_rewriting() {
    let dir = folder("legacy-shortcuts-no-input");
    std::fs::write(
        dir.join(settings::FILE),
        r#"{"music": 20, "bindings": {"library.draw": "F1", "library.shuffle": "F3", "phase.second_main": null, "obsolete.command": "F4"}}"#,
    )
    .unwrap();

    let loaded = settings::load(&dir);
    assert_eq!(loaded.problem, None);
    let read = loaded.settings.unwrap();
    assert_eq!(read.music, 20);
    let shortcuts = Bindings::from_input(&read.input);
    for (id, expected) in [("library.draw", Some("F1")), ("phase.second_main", None)] {
        let (_, command) = commands::command(id).unwrap();
        for mac in [true, false] {
            assert_eq!(shortcuts.get(command, mac), expected, "{id}");
        }
    }
    for mac in [true, false] {
        let chord = kit_ui::element::Chord::parse("F3", mac).unwrap();
        assert_eq!(shortcuts.table_owner(chord, mac), Some("library.shuffle"));
    }
    assert!(!read.input.keyboard.contains_key("obsolete.command"));
    settings::save(&dir, read.clone(), &loaded.unknown).unwrap();
    let written: Value =
        serde_json::from_slice(&std::fs::read(dir.join(settings::FILE)).unwrap()).unwrap();
    assert!(written.get("bindings").is_none());
    assert_eq!(
        written["input"]["keyboard"]["phase.second_main"],
        Value::Null
    );
    assert!(
        written["input"]["keyboard"]
            .get("phase.second_main")
            .is_some()
    );
    let reloaded = settings::load(&dir).settings.unwrap();
    assert_eq!(reloaded, read);
    let chord = kit_ui::element::Chord::parse("F3", true).unwrap();
    assert_eq!(
        Bindings::from_input(&reloaded.input).table_owner(chord, true),
        Some("library.shuffle")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_table_shortcuts_move_into_the_input_map_and_survive_a_save() {
    let dir = folder("legacy-bindings");
    std::fs::write(
        dir.join(settings::FILE),
        r#"{
            "version": 2,
            "bindings": {
                "library.draw": "F1",
                "library.shuffle": "Cmd+F1",
                "phase.second_main": null,
                "library.search": "Unreadable",
                "lobby.change_deck": "F2",
                "obsolete.command": "F4"
            },
            "input": {
                "keyboard": {"inspect": "O", "lobby.change_deck": null},
                "controller": {"cancel": "select"}
            }
        }"#,
    )
    .unwrap();

    let loaded = settings::load(&dir);
    let read = loaded.settings.unwrap();
    assert_eq!(loaded.problem, None);
    let shortcuts = Bindings::from_input(&read.input);
    for (id, expected) in [
        ("library.draw", Some("F1")),
        ("library.shuffle", Some("Cmd+F1")),
        ("phase.second_main", None),
        ("library.search", Some("F3")),
        ("lobby.change_deck", None),
    ] {
        let (_, command) = commands::command(id).unwrap();
        for mac in [true, false] {
            assert_eq!(shortcuts.get(command, mac), expected, "{id}");
        }
    }
    assert!(!read.input.keyboard.contains_key("obsolete.command"));
    assert_eq!(read.input.keyboard["inspect"].as_deref(), Some("O"));
    assert_eq!(read.input.controller["cancel"].as_deref(), Some("select"));

    settings::save(&dir, read.clone(), &loaded.unknown).unwrap();
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(settings::FILE)).unwrap()).unwrap();
    assert!(written.get("bindings").is_none());
    assert_eq!(written["input"]["keyboard"]["library.draw"], json!("F1"));
    assert_eq!(
        written["input"]["keyboard"]["library.shuffle"],
        json!("Cmd+F1")
    );
    assert_eq!(settings::load(&dir).settings, Some(read));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_newer_file_keeps_the_fields_this_build_does_not_know_when_rewritten() {
    let dir = folder("newer");
    std::fs::write(
        dir.join(settings::FILE),
        json!({
            "version": 4_294_967_296_u64,
            "music": 20,
            "a_later_setting": {"on": true},
            "stops": {"aLaterChoice": false, "autoTap": false},
            "input": {"a_later_device": {"inspect": "F2"}},
        })
        .to_string(),
    )
    .unwrap();
    let loaded = settings::load(&dir);
    assert_eq!(loaded.problem, None);
    let mut read = loaded.settings.unwrap();
    assert_eq!(read.music, 20);
    assert!(!read.stops.auto_tap);
    read.apply(Setting::AutoTap(true));
    read.apply(Setting::Effects(5));
    settings::save(&dir, read.clone(), &loaded.unknown).unwrap();
    let text = std::fs::read_to_string(dir.join(settings::FILE)).unwrap();
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(written["version"], json!(4_294_967_296_u64));
    assert_eq!(written["a_later_setting"], json!({"on": true}));
    assert_eq!(written["stops"]["aLaterChoice"], json!(false));
    assert_eq!(written["stops"]["autoTap"], json!(true));
    assert_eq!(written["input"]["a_later_device"], json!({"inspect": "F2"}));
    assert_eq!(written["effects"], json!(5));
    let again = settings::load(&dir);
    assert_eq!(again.settings, Some(read));
    assert_eq!(again.unknown, loaded.unknown);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_saver_writes_the_last_change_before_its_drop_returns() {
    let dir = folder("saver-drop");
    let (_, saver) = Saver::open(dir.clone(), |error| panic!("{error}"));
    let mut changed = Settings::default();
    for music in [10, 20, 30] {
        changed.apply(Setting::Music(music));
        saver.save(changed.clone());
    }
    drop(saver);
    assert_eq!(settings::load(&dir).settings, Some(changed));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_settings_write_that_fails_calls_the_failure_hook_and_does_not_panic() {
    let dir = folder("saver-blocked");
    let file = dir.join("file");
    std::fs::write(&file, b"not a folder").unwrap();
    let (sender, failures) = std::sync::mpsc::channel();
    let (_, saver) = Saver::open(file.join("inside"), move |error| {
        let _ = sender.send(error.to_owned());
    });
    saver.save(Settings::default());
    drop(saver);
    let failures: Vec<String> = failures.try_iter().collect();
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("inside"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_one_live_client_can_write_a_data_folder_until_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let (loaded, first) = Saver::open(dir.to_path_buf(), |error| panic!("{error}"));
    assert_eq!(loaded, Loaded::default());

    let (sender, failures) = std::sync::mpsc::channel();
    let (_, second) = Saver::open(dir.to_path_buf(), move |error| {
        sender.send(error.to_owned()).unwrap();
    });
    second.save(Settings::default());
    drop(second);
    assert!(failures.try_recv().unwrap().contains("another client"));
    assert!(!dir.join(settings::FILE).exists());

    first.save(Settings {
        music: 20,
        ..Settings::default()
    });
    drop(first);
    let (loaded, next) = Saver::open(dir.to_path_buf(), |error| panic!("{error}"));
    assert_eq!(loaded.settings.unwrap().music, 20);
    next.save(Settings {
        music: 40,
        ..Settings::default()
    });
    drop(next);
    assert_eq!(settings::load(dir).settings.unwrap().music, 40);
}

#[test]
fn a_primary_file_that_cannot_be_read_does_not_stop_the_backup_from_loading() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    std::fs::create_dir(dir.join(settings::FILE)).unwrap();
    std::fs::write(dir.join(settings::BACKUP), br#"{"music": 20}"#).unwrap();
    let (sender, failures) = std::sync::mpsc::channel();
    let (loaded, saver) = Saver::open(dir.to_path_buf(), move |error| {
        sender.send(error.to_owned()).unwrap();
    });
    assert!(loaded.problem.is_some());
    assert_eq!(loaded.settings.unwrap().music, 20);
    saver.save(Settings::default());
    drop(saver);
    assert!(failures.try_recv().is_ok());
    assert!(dir.join(settings::FILE).is_dir());
}

#[test]
fn settings_cut_at_every_length_and_leftover_partials_never_panic_or_delete() {
    let scratch = tempfile::tempdir().unwrap();
    let seed_dir = scratch.path().join("seed");
    let mut changed = Settings::default();
    changed.apply(Setting::Music(12));
    changed.apply(Setting::Graphics(Graphics::Enhanced));
    changed.calibrated_brand = Some("Māori".to_owned());
    settings::save(&seed_dir, changed.clone(), &Unknown::new()).unwrap();
    let bytes = std::fs::read(seed_dir.join(settings::FILE)).unwrap();

    for len in 0..=bytes.len() {
        let dir = scratch.path().join("case");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(settings::FILE), &bytes[..len]).unwrap();

        let loaded = settings::load(&dir);
        if len < bytes.len() {
            assert_eq!(loaded.settings, None, "truncated at {len} bytes");
            assert!(loaded.problem.is_some(), "truncated at {len} bytes");
            assert_eq!(
                std::fs::read(dir.join(settings::UNREADABLE)).unwrap(),
                &bytes[..len]
            );
        } else {
            assert_eq!(loaded.settings, Some(changed.clone()));
            assert_eq!(loaded.problem, None);
        }
    }

    let partial_name = format!("{}.partial", settings::FILE);
    for prefix in [0, 1, bytes.len() / 2, bytes.len() - 1, bytes.len()] {
        let only_partial = scratch.path().join("only-partial");
        let _ = std::fs::remove_dir_all(&only_partial);
        std::fs::create_dir_all(&only_partial).unwrap();
        std::fs::write(only_partial.join(&partial_name), &bytes[..prefix]).unwrap();
        assert_eq!(settings::load(&only_partial), Loaded::default());
        assert!(only_partial.join(&partial_name).is_file());

        let beside_good = scratch.path().join("beside-good");
        let _ = std::fs::remove_dir_all(&beside_good);
        std::fs::create_dir_all(&beside_good).unwrap();
        std::fs::write(beside_good.join(settings::FILE), &bytes).unwrap();
        std::fs::write(beside_good.join(&partial_name), &bytes[..prefix]).unwrap();
        let loaded = settings::load(&beside_good);
        assert_eq!(loaded.settings, Some(changed.clone()));
        assert_eq!(loaded.problem, None);
        assert!(beside_good.join(&partial_name).is_file());
    }
}
