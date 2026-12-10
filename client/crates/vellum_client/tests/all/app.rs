//! The app run as an agent runs it: a fixture replayed with no window for three seconds exits
//! with status 0, prints the frame log's summary and names a log that reads back. And the
//! options a release build lacks are not options without `tools`, and read as given with it;
//! `--replay` names a file that exists.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use app_client::{Client, Config, Input};
use kit_base::data::profiles;
use vellum_client::app::{DATA_RELOADED, FIRST_SHOWN, LIVE_SOCKET};
use vellum_client::frame_log;
use vellum_client::options::Options;
use vellum_inspect::data::{Snapshot, TUNING_FILES};

use super::live::{App, exchange};

#[test]
fn a_seeded_agent_game_finishes_with_images_nowhere() {
    // Agent runs disable telemetry, and neither the updater nor the table relay starts here.
    let scans = tempfile::tempdir().expect("an empty scan cache");
    let output = Command::new(env!("CARGO_BIN_EXE_vellum"))
        .args([
            "--window",
            "none",
            "--agent",
            "greedy",
            "--deck",
            "legacy-jeskai-control",
            "--seed",
            "7",
            "--images",
            "nowhere",
        ])
        .env("VELLUM_CLIENT_SCANS", scans.path())
        .output()
        .expect("the app starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "seed 7 failed; repeat with --window none --agent greedy --seed 7 --images nowhere: {}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
    let path = stdout
        .lines()
        .find_map(|line| line.strip_prefix("frame log: "))
        .unwrap_or_else(|| panic!("no frame log in {stdout}"));
    let log = frame_log::read(path.as_ref()).expect("the log reads back");
    let summary = log.summary.expect("the run wrote its summary");
    assert!(summary.frames > 0, "no frame was drawn");
    assert!(summary.result.is_some(), "seed 7 did not finish a game");
    let _ = fs::remove_file(path);
}

#[test]
fn a_silent_image_origin_does_not_stop_frames() {
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    let scans = tempfile::tempdir().expect("an empty scan cache");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (accepted, connected) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (_stream, _) = listener.accept().unwrap();
        accepted.send(()).unwrap();
        let _ = held.recv();
    });
    let mut child = Command::new(env!("CARGO_BIN_EXE_vellum"))
        .args([
            "--fixture",
            "pay-default",
            "--window",
            "none",
            "--for",
            "120s",
            "--images",
            &origin,
        ])
        .env("VELLUM_CLIENT_SCANS", scans.path())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the app starts");
    let stdout = child.stdout.take().unwrap();
    let mut app = App(child);
    let mut lines = BufReader::new(stdout).lines().map_while(Result::ok);
    let socket = lines
        .by_ref()
        .find_map(|line| {
            line.strip_prefix(&format!("{LIVE_SOCKET} "))
                .map(str::to_owned)
        })
        .expect("the app names its live socket");
    assert!(lines.by_ref().any(|line| line.starts_with(FIRST_SHOWN)));
    connected
        .recv()
        .expect("the image request reached the silent origin");
    let answer = exchange(&socket, "png");
    let (status, picture) = answer
        .split_once('\n')
        .expect("the PNG request has a response");
    assert_eq!(status, "ok", "{picture}");
    let picture = Path::new(picture.trim());
    assert!(
        fs::metadata(picture)
            .expect("the picture was written")
            .len()
            > 1000
    );
    fs::remove_file(picture).unwrap();
    assert_eq!(exchange(&socket, "quit"), "ok\n");
    let path = lines
        .find_map(|line| line.strip_prefix("frame log: ").map(PathBuf::from))
        .expect("the app names its frame log");
    drop(release);
    server.join().unwrap();
    assert!(app.0.wait().unwrap().success());
    fs::remove_file(path).unwrap();
}

#[test]
fn a_fixture_with_no_window_runs_for_its_time_and_logs_its_frames() {
    let output = Command::new(env!("CARGO_BIN_EXE_vellum"))
        .args([
            "--fixture",
            "verbs-zones",
            "--window",
            "none",
            "--for",
            "3s",
        ])
        .output()
        .expect("the app starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "the app failed: {}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains(FIRST_SHOWN), "{stdout}");
    let path = stdout
        .lines()
        .find_map(|line| line.strip_prefix("frame log: "))
        .unwrap_or_else(|| panic!("no frame log named in:\n{stdout}"));
    let log = frame_log::read(path.as_ref()).expect("the log reads back");
    let summary = log.summary.expect("the run wrote its summary");
    assert!(summary.frames > 0, "no frame was drawn");
    assert_eq!(log.run.window, "none");
    assert_eq!(log.run.fixture.as_deref(), Some("verbs-zones"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn exit_at_first_frame_ends_the_run_after_one_shown_frame() {
    // The startup instruction count runs the start screen this way, with a home folder that
    // holds no settings, journal or calibration. `--for` only stops a run that never ends.
    let home = tempfile::tempdir().expect("an empty home folder");
    let scans = tempfile::tempdir().expect("an empty scan cache");
    let output = Command::new(env!("CARGO_BIN_EXE_vellum"))
        .args([
            "--window",
            "none",
            "--tier",
            "baseline",
            "--exit-at-first-frame",
            "--for",
            "120s",
        ])
        .env("HOME", home.path())
        .env("VELLUM_CLIENT_SCANS", scans.path())
        .output()
        .expect("the app starts");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "the app failed: {}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains(FIRST_SHOWN), "{stdout}");
    let path = stdout
        .lines()
        .find_map(|line| line.strip_prefix("frame log: "))
        .unwrap_or_else(|| panic!("no frame log named in:\n{stdout}"));
    let log = frame_log::read(path.as_ref()).expect("the log reads back");
    let summary = log.summary.expect("the run wrote its summary");
    assert_eq!(summary.frames, 1, "the run went on after its first frame");
    let _ = fs::remove_file(path);
}

#[test]
fn a_watched_app_probes_with_checkout_tuning_and_reloads_when_paused() {
    let directory = copy_tuning("app");
    fs::write(
        directory.join("tier-probe.json"),
        r#"{"frames":1,"share":0.3333}"#,
    )
    .unwrap();
    // The runtime limit catches a missing reload. A successful run ends on the live quit request.
    let mut child = Command::new(env!("CARGO_BIN_EXE_vellum"))
        .args([
            "--fixture",
            "verbs-zones",
            "--window",
            "none",
            "--for",
            "120s",
            "--watch",
            "--pause-at",
            "0ms",
            "--tier",
            "automatic",
        ])
        .env_remove("TMPDIR")
        .env("VELLUM_CLIENT_DATA", &directory)
        .stdout(Stdio::piped())
        .spawn()
        .expect("the app starts");
    let stdout = child.stdout.take().expect("the app's output is a pipe");
    let mut app = App(child);
    let mut lines = BufReader::new(stdout).lines().map_while(Result::ok);
    let socket_prefix = format!("{LIVE_SOCKET} ");
    let socket = lines
        .find_map(|line| line.strip_prefix(&socket_prefix).map(str::to_owned))
        .expect("the app names its live socket");
    assert!(
        lines.by_ref().any(|line| line.starts_with(FIRST_SHOWN)),
        "the app exited before showing its first frame"
    );
    let verbs = OpenOptions::new()
        .write(true)
        .open(directory.join("verbs.json"))
        .unwrap();
    let modified = verbs.metadata().unwrap().modified().unwrap();
    verbs
        .set_modified(modified - Duration::from_secs(1))
        .unwrap();
    drop(verbs);

    assert!(
        lines.by_ref().any(|line| line == DATA_RELOADED),
        "the app exited before reloading the edit at the pause"
    );
    assert_eq!(exchange(&socket, "quit"), "ok\n");
    let path = lines
        .find_map(|line| line.strip_prefix("frame log: ").map(PathBuf::from))
        .expect("the app names its frame log");
    assert!(app.0.wait().expect("the app ends after quit").success());
    fs::remove_dir_all(directory).unwrap();
    let log = frame_log::read(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(log.run.pause_at_ms, Some(0.0));
    let tier = log.tier.unwrap();
    assert_eq!(tier.setting, "automatic");
    assert_eq!(tier.probe_frames, Some(1));
    let reloads: Vec<_> = log
        .inputs
        .into_iter()
        .filter(|input| {
            matches!(
                input,
                frame_log::InputLine::DataReloaded {}
                    | frame_log::InputLine::DataReloadFailed { .. }
            )
        })
        .collect();
    assert_eq!(reloads, [frame_log::InputLine::DataReloaded {}]);
}

fn copy_tuning(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("client-watch-{name}-{}", std::process::id()));
    let source = Path::new("data/client");
    let effects = source.join("effects");
    let effect_names = vellum_test_files::read_dir(&effects)
        .unwrap()
        .map(|entry| Path::new("effects").join(entry.unwrap().file_name()));
    for name in TUNING_FILES
        .into_iter()
        .chain(profiles::FILES)
        .map(std::path::PathBuf::from)
        .chain(effect_names)
    {
        let target = directory.join(&name);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, vellum_test_files::read(source.join(name)).unwrap()).unwrap();
    }
    directory
}

#[test]
fn reload_detects_equal_length_and_timestamp_edits_and_keeps_the_last_valid_tuning() {
    let directory = copy_tuning("snapshot");
    let tuning = directory.join("tier-probe.json");
    let before = r#"{"frames":1,"share":0.3333}"#;
    let after = r#"{"frames":2,"share":0.3333}"#;
    fs::write(&tuning, before).unwrap();

    let watched = directory.clone();
    let mut watch = vellum_host::DataWatch::new(move || Snapshot::read(&watched), Snapshot::parse);
    let mut client = Client::new(watch.poll().unwrap().unwrap(), Config::LARGEST);
    assert_eq!(client.data().tier_probe.frames, 1);

    let original = fs::metadata(&tuning).unwrap();
    fs::write(&tuning, after).unwrap();
    OpenOptions::new()
        .write(true)
        .open(&tuning)
        .unwrap()
        .set_modified(original.modified().unwrap())
        .unwrap();
    let edited = fs::metadata(&tuning).unwrap();
    assert_eq!(edited.len(), original.len());
    assert_eq!(edited.modified().unwrap(), original.modified().unwrap());
    client.handle(Input::Data(watch.poll().unwrap().unwrap()));
    assert_eq!(client.data().tier_probe.frames, 2);

    let effect = directory.join("effects/beam.json");
    let effect_bytes = fs::read(&effect).unwrap();
    fs::remove_file(&effect).unwrap();
    let error = watch.poll().unwrap().unwrap_err();
    assert!(
        error.replace('\\', "/").contains("effects/beam.json"),
        "{error}"
    );
    client.handle(Input::DataError(error));
    assert!(client.data().effects.get("beam").is_some());
    assert!(watch.poll().is_none());
    fs::write(&effect, effect_bytes).unwrap();
    client.handle(Input::Data(watch.poll().unwrap().unwrap()));
    assert!(client.data().effects.get("beam").is_some());

    fs::write(&tuning, "{").unwrap();
    let error = watch.poll().unwrap().unwrap_err();
    assert!(error.contains("tier-probe.json"), "{error}");
    client.handle(Input::DataError(error));
    assert_eq!(client.data().tier_probe.frames, 2);
    assert!(watch.poll().is_none());

    fs::remove_file(&tuning).unwrap();
    let error = watch.poll().unwrap().unwrap_err();
    assert!(error.contains("tier-probe.json"), "{error}");
    client.handle(Input::DataError(error));
    assert_eq!(client.data().tier_probe.frames, 2);
    assert!(watch.poll().is_none());

    fs::write(&tuning, before).unwrap();
    client.handle(Input::Data(watch.poll().unwrap().unwrap()));
    assert_eq!(client.data().tier_probe.frames, 1);
    assert!(watch.poll().is_none());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_release_build_has_no_fixture_option() {
    let arguments = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };
    let without = Options::parse(&arguments(&["--fixture", "verbs-zones"]), false);
    assert!(without.is_err_and(|error| error.contains("--fixture is not an option")));
    let paused = Options::parse(&arguments(&["--pause-at", "1500ms"]), false);
    assert!(paused.is_err());
    let with = Options::parse(
        &arguments(&["--fixture", "verbs-zones", "--for", "3s"]),
        true,
    )
    .expect("a debug build replays");
    assert_eq!(with.fixture.as_deref(), Some("verbs-zones"));
    let agent = |words: &[&str], tools| Options::parse(&arguments(words), tools);
    assert!(agent(&["--agent", "expert"], false).is_err());
    let played = agent(
        &[
            "--agent",
            "expert",
            "--seed",
            "7",
            "--search-class",
            "default",
        ],
        true,
    )
    .expect("a debug build plays a game for the viewer");
    assert_eq!(played.agent.as_deref(), Some("expert"));
    assert_eq!(played.opponent, vellum_client::options::OPPONENT);
    assert_eq!(played.deck, vellum_client::options::DECK);
    assert_eq!(played.seed, 7);
    assert_eq!(played.search_class, vellum_host::Class::Default);
    let fish = agent(&["--agent", "expert", "--deck", "forgetful-fish"], true)
        .expect("a debug build plays forgetful-fish");
    assert_eq!(fish.deck, "forgetful-fish");
    assert!(agent(&["--deck", "forgetful-fish"], false).is_err());
    assert!(
        agent(&["--deck", "unknown-deck"], true)
            .is_err_and(|error| error.contains("dimir-hogaak") && error.contains("forgetful-fish"))
    );
    let plain = agent(&["--agent", "expert"], true).expect("a game for the viewer");
    assert_eq!(
        plain.search_class,
        vellum_host::Class::Default,
        "the AI searches in the web app's class unless a run compares another"
    );
    assert!(agent(&["--search-class", "idle"], true).is_err());
    let offered = agent(&["--offer", "expert", "--offer", "random"], true)
        .expect("a debug build offers retired agents");
    assert_eq!(offered.offer, ["expert", "random"]);
    assert!(agent(&["--offer", "expert"], false).is_err());
    assert!(agent(&["--offer", "nobody"], true).is_err_and(|error| error.contains("nobody")));
    let fixed = agent(&["--fixed-hz", "60"], true).expect("a debug build fixes the rate");
    assert_eq!(fixed.fixed_hz, Some(60));
    assert!(agent(&["--fixed-hz", "60"], false).is_err());
    assert!(agent(&["--fixed-hz", "0"], true).is_err());
}

#[test]
fn replay_resumes_only_a_file_that_exists() {
    let parse = |words: &[&str], tools| {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        Options::parse(&words, tools)
    };
    let missing = std::env::temp_dir().join("client-no-such-replay.json");
    let missing = missing.to_str().expect("a path");
    assert!(
        parse(&["--replay", missing], true).is_err_and(|error| error.contains("no such file")),
        "a missing replay file is a usage error"
    );
    let file = std::env::temp_dir().join(format!("client-replay-{}.json", std::process::id()));
    std::fs::write(&file, "{}").expect("a file");
    let path = file.to_str().expect("a path");
    let resumed = parse(&["--replay", path], true).expect("a debug build resumes a file");
    assert_eq!(resumed.replay.as_deref(), Some(file.as_path()));
    assert!(parse(&["--replay", path], false).is_err());
    assert!(parse(&["--replay", path, "--fixture", "verbs-zones"], true).is_err());
    let _ = std::fs::remove_file(&file);
}

/// The window a run opens: `--window` only when it is given, and otherwise the saved Full
/// Screen setting. The setting itself is never rewritten by the option.
#[test]
fn the_window_is_the_saved_mode_unless_the_option_is_given() {
    use app_client::settings::{Settings, WindowMode};
    use vellum_client::options::Window;
    let parse = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        Options::parse(&words, true).expect("the options parse")
    };
    let saved = |mode| Settings {
        window_mode: mode,
        ..Settings::default()
    };
    let windowed = saved(WindowMode::Windowed);
    let fullscreen = saved(WindowMode::Fullscreen);
    let absent = parse(&[]);
    assert_eq!(absent.window, None);
    assert_eq!(
        vellum_client::app::window_of(&absent, Some(&windowed)),
        Window::Foreground
    );
    assert_eq!(
        vellum_client::app::window_of(&absent, Some(&fullscreen)),
        Window::Fullscreen
    );
    // With no saved settings, as for an agent's run, the run opens in full screen.
    assert_eq!(
        vellum_client::app::window_of(&absent, None),
        Window::Fullscreen
    );
    let given = parse(&["--window", "fullscreen"]);
    assert_eq!(
        vellum_client::app::window_of(&given, Some(&windowed)),
        Window::Fullscreen
    );
    // The option does not touch the settings it overrides.
    assert_eq!(windowed.window_mode, WindowMode::Windowed);
}

#[test]
fn windowless_tools_run_defaults_to_images_nowhere() {
    use vellum_host::ImageOrigin;
    let parse = |words: &[&str], tools: bool| {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        Options::parse(&words, tools).expect("the options parse")
    };
    assert_eq!(
        parse(&["--window", "none"], true).images,
        ImageOrigin::Nowhere
    );
    assert_eq!(
        parse(&["--window", "foreground"], true).images,
        ImageOrigin::Live
    );
    assert_eq!(parse(&[], true).images, ImageOrigin::Live);
    assert_eq!(
        parse(&["--window", "none", "--images", "live"], true).images,
        ImageOrigin::Live
    );
    assert_eq!(
        parse(&["--window", "none"], false).images,
        ImageOrigin::Live
    );
}
