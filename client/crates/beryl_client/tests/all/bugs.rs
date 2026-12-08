//! Bug reports: an app replaying `pay-default` with no window, driven to press Cmd+B, take the
//! whole window, describe the bug and submit it, writes a report folder into `$BERYL_BUGS` with
//! the picture of the frozen frame, its element tree, the frame log, the latest views, the
//! recording's moment in `ui.json` and the files every report holds. With local filing enabled,
//! it also hands that report's ID to the filing command.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use app_client::settings::{Locale, Settings};
use beryl_client::app::telemetry::Hooks;
use beryl_client::bugs::SAVED;
use beryl_client::options::Options;
use beryl_client::settings::Unknown;
use beryl_session::bugs::{archive, filing::FINISHED};
use beryl_telemetry::{Consent, FakeClock, Kind, ReceiptStatus, Urls};
use kit_ui::input::Size;

/// The app, stopped when dropped.
struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Opens the report, waits for its capture, takes the whole window, and submits it.
fn submit_report(description: &str) -> [String; 6] {
    [
        "key Cmd+B".to_owned(),
        "still".to_owned(),
        "key space".to_owned(),
        "still".to_owned(),
        format!("type field \"description\" \"{description}\""),
        "press button \"Submit\"".to_owned(),
    ]
}

/// Only the first Cmd+B has a time, because the frozen moment is checked. The next `still`
/// waits for the save and its notice to finish before opening the second report. The last
/// line keeps the run going while the reports are saved and filed.
fn replay_script() -> String {
    let first = submit_report("the pay bar never filled").join("\n");
    let second = submit_report("another report in this run").join("\n");
    format!("at 1000ms {first}\nstill\n{second}\nat 60000ms move 10,10\n")
}

#[test]
fn a_report_saved_from_a_replay_holds_the_picture_the_tree_and_the_logs() {
    let temp = std::env::temp_dir().join(format!("client bugs {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("a temporary folder");
    let bugs = temp.join("bugs");
    let script = temp.join("report.drive");
    std::fs::write(&script, replay_script()).expect("the script is written");
    let mut command = Command::new(env!("CARGO_BIN_EXE_beryl"));
    stub_filing(&mut command, &temp);
    let mut child = command
        .args([
            "--fixture",
            "pay-default",
            "--window",
            "none",
            "--for",
            "60s",
        ])
        .arg("--drive")
        .arg(&script)
        .env("BERYL_BUGS", &bugs)
        // Under cargo the report asks git for the commit; a bundled app has no checkout to ask,
        // so the test runs the app as one and the report must hold the build's commit.
        .env_remove("CARGO_MANIFEST_DIR")
        .stdout(Stdio::piped())
        .spawn()
        .expect("the app starts");
    let stdout = child.stdout.take().expect("the app's output is a pipe");
    let app = App(child);
    let mut output = BufReader::new(stdout);
    let [first, second] = saved_reports(&mut output);
    for folder in [&first, &second] {
        assert_report_files(&bugs, folder);
        assert_filing(&temp, folder);
    }

    let read = |file: &str| std::fs::read_to_string(first.join(file)).expect("a text file");
    let report = read("report.md");
    assert!(report.contains("status: open\n"), "{report}");
    assert!(report.contains("the pay bar never filled"), "{report}");
    let run = report
        .lines()
        .find_map(|line| line.strip_prefix("client_run: "))
        .expect("the report records a run ID");
    assert_eq!(run.len(), 32, "{run}");
    // The commit is the one the binary was built from, not the `unknown` of a program that never
    // recorded it.
    let commit = report
        .lines()
        .find_map(|line| line.strip_prefix("commit: "))
        .expect("the report records a commit");
    assert!(!commit.starts_with("unknown"), "{report}");
    let tree = read("tree.txt");
    assert!(tree.starts_with("game"), "{tree}");
    assert!(
        !tree.contains("region \"bug report\""),
        "the picture shows nothing of the report: {tree}"
    );
    // The report records where the replay was, so `just client tree` can reopen it with no game.
    assert_replay_moment(&read("ui.json"));
    // The window is the app's 1600 by 900 points at the scale of a run with no window.
    let window = std::fs::read(first.join("window.png")).expect("the picture");
    let scale = u32::from(beryl_client::options::WINDOWLESS_SCALE);
    assert!(
        report.contains(&format!(
            "viewport: landscape, 1600×900 points at {scale}× scale"
        )),
        "{report}"
    );
    let size = [1600 * scale, 900 * scale].map(u32::to_be_bytes).concat();
    assert_eq!(&window[16..24], size.as_slice(), "a 1600 by 900 point PNG");
    let second_report =
        std::fs::read_to_string(second.join("report.md")).expect("the second report");
    assert!(second_report.contains("another report in this run"));
    assert!(second_report.contains(&format!("client_run: {run}\n")));
    // Keep stdout open until the app stops.
    drop(app);
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn a_windowless_report_retries_and_shows_its_worker_receipt_with_collection_off() {
    const DESCRIPTION: &str = "The start screen stopped responding";
    let temp = tempfile::tempdir().expect("an isolated desktop profile");
    let dirs = beryl_shell::Dirs {
        data: temp.path().to_owned(),
        logs: temp.path().join("logs"),
        bugs: temp.path().join("bugs"),
    };
    let settings = Settings {
        analytics_answered: true,
        locale: Some(Locale::English),
        ..Settings::default()
    };
    beryl_client::settings::save(&dirs.data, settings.clone(), &Unknown::new())
        .expect("save the player's settings");
    let worker = TcpListener::bind("127.0.0.1:0").expect("bind a loopback Worker");
    worker.set_nonblocking(true).expect("bound the accept wait");
    let urls = Urls {
        worker_base: format!("http://{}", worker.local_addr().unwrap()),
        ..Urls::none()
    };
    let clock = Arc::new(FakeClock::default());
    let hooks = Hooks::start_with_clock(dirs.data.clone(), Some(&settings), urls, clock.clone());
    let uploader = hooks
        .weak_telemetry()
        .and_then(|telemetry| telemetry.upgrade())
        .expect("the report uploader is enabled");
    assert_eq!(uploader.consent(), Consent::NO);
    let socket =
        beryl_client::live::socket_path(&beryl_client::live::socket_dir(), std::process::id());
    let options = Options::parse(
        &[
            "--window", "none", "--for", "30s", "--scale", "1", "--images", "nowhere",
        ]
        .map(str::to_owned),
        true,
    )
    .expect("windowless options");

    std::thread::scope(|scope| {
        let driver = scope.spawn(|| {
            until("the desktop live socket opens", || {
                socket.exists().then_some(())
            });
            let socket = socket.to_str().expect("a UTF-8 socket path");
            let ask = |request: &str| {
                let reply = super::live::exchange(socket, request);
                assert!(reply.starts_with("ok\n"), "{request}: {reply}");
                reply
            };
            assert!(!ask("tree").contains("report receipts"));
            // Finish the startup scan before filing. The new report can only be picked up by
            // the scan that receiving the save result schedules.
            uploader.flush(PATIENCE);
            for action in submit_report(DESCRIPTION) {
                ask(&format!("do {action}"));
            }

            let first = worker_reply(&worker, "429 Too Many Requests", "");
            uploader.flush(PATIENCE);
            let retry_in =
                uploader.status().waits[Kind::Bundle.index()].expect("a 429 schedules a retry");
            let reports = archive::active(&dirs.bugs).expect("read the saved reports");
            let [report] = reports.as_slice() else {
                panic!("expected one saved report, got {reports:?}");
            };
            let markdown = std::fs::read_to_string(report.join("report.md")).unwrap();
            assert!(markdown.contains(DESCRIPTION));
            assert!(report.join("screenshot.png").is_file());
            let entry = format!("reports/{}/report.md", report_id(report));
            assert!(first.starts_with(b"PK\x03\x04"));
            assert!(
                first
                    .windows(entry.len())
                    .any(|bytes| bytes == entry.as_bytes())
            );
            assert_eq!(uploader.spool_folder().entries().len(), 1);
            assert!(beryl_telemetry::receipts(&dirs.data).is_empty());
            assert!(!ask("tree").contains("report receipts"));

            clock.advance(retry_in);
            let second = worker_reply(&worker, "201 Created", r#"{"id":"wrk-9"}"#);
            assert!(second == first, "the retry sends the same bundle");
            uploader.flush(PATIENCE);
            assert!(uploader.spool_folder().entries().is_empty());
            let receipts = beryl_telemetry::receipts(&dirs.data);
            let [receipt] = receipts.as_slice() else {
                panic!("expected one stored receipt, got {receipts:?}");
            };
            assert_eq!(receipt.status, ReceiptStatus::Accepted);
            assert_eq!(receipt.report.as_deref(), Some(report_id(report)));
            let tree = ask("tree");
            assert!(tree.contains("report receipts"), "{tree}");
            assert!(tree.contains("Sent 2026-01-01 00:00 · ID wrk-9"), "{tree}");
            ask("quit");
        });
        let run = beryl_client::app::run_windowless_with_telemetry(&options, &dirs, hooks);
        driver
            .join()
            .expect("the desktop report reaches the Worker");
        run.expect("the desktop app exits cleanly");
    });
}

const PATIENCE: Duration = Duration::from_secs(20);

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(result) = ready() {
            return result;
        }
        assert!(start.elapsed() < PATIENCE, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Reads the entire request before answering so the test observes the upload itself.
fn worker_reply(worker: &TcpListener, status: &str, body: &str) -> Vec<u8> {
    let mut stream = until("a POST to the Worker", || match worker.accept() {
        Ok((stream, _)) => Some(stream),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => None,
        Err(error) => panic!("the Worker cannot accept a connection: {error}"),
    });
    // Winsock inherits the listener's nonblocking mode, so reads can fail before bytes arrive.
    stream.set_nonblocking(false).expect("enable bounded reads");
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut reader = BufReader::new(&mut stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "POST /bug-reports HTTP/1.1");
    let mut length = None;
    let mut content_type = None;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0, "truncated headers");
        if line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').expect("an HTTP header");
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse().unwrap());
        }
        if name.eq_ignore_ascii_case("content-type") {
            content_type = Some(value.trim().to_owned());
        }
        assert!(!name.eq_ignore_ascii_case("x-beryl-install"));
    }
    assert_eq!(content_type.as_deref(), Some("application/zip"));
    let mut request = vec![0; length.expect("the ZIP body length")];
    reader.read_exact(&mut request).expect("read the ZIP body");
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .expect("write the Worker response");
    request
}

#[test]
fn a_replayed_report_keeps_the_orientation_and_scale_of_its_frozen_frame() {
    use app_client::{Client, Config, Input};
    use beryl_client::{bugs::Bugs, fixture};
    use kit_ui::input::{Input as Device, Insets, Rect};

    let folder = tempfile::tempdir().expect("report directory");
    let fixture_path = folder.path().join("pay-default.json");
    fixture::write("pay-default", &fixture_path).expect("fixture writes");
    let mut recording =
        fixture::Fixture::read(folder.path(), "pay-default").expect("fixture reads");
    let reports = folder.path().join("reports");
    let mut bugs = Bugs::new(reports.clone());
    let (sender, receiver) = std::sync::mpsc::channel();
    bugs.attach(beryl_host::Inbox::new(sender, || true));
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    if let Some(cards) = recording.cards() {
        client.handle(Input::Cards(Box::new(cards)));
    }
    for update in recording.due(0) {
        let input = Input::Update(Box::new(update));
        bugs.seen(&input);
        client.handle(input);
    }

    let portrait = Size {
        width: 393.0,
        height: 852.0,
    };
    let landscape = Size {
        width: 852.0,
        height: 393.0,
    };
    let surface = |size, scale| {
        Input::Device(Device::Surface {
            size,
            scale,
            safe_area: Insets::default(),
        })
    };
    // The clocks are in nanoseconds since the recording started at 0.
    for (time, at_ms, description, orientation, captured, rotated, scale) in [
        (
            1_000_000_000,
            1000,
            "First capture",
            "portrait",
            portrait,
            landscape,
            3.0,
        ),
        (
            2_500_000_000,
            2500,
            "Second capture",
            "landscape",
            landscape,
            portrait,
            2.0,
        ),
    ] {
        client.handle(surface(captured, scale));
        client.frame(time);
        bugs.freeze(Some(recording.replayed_at(time)));
        assert!(bugs.capture_wanted(false));
        bugs.after(&client);

        client.handle(surface(rotated, 1.0));
        client.frame(time + 1);
        bugs.save(
            &app_client::command::Request::SaveBug {
                description: description.to_owned(),
                ai: false,
                region: Rect {
                    width: captured.width,
                    height: captured.height,
                    ..Rect::default()
                },
                window: captured,
            },
            None,
            None,
        );
        let saved = receiver.recv_timeout(std::time::Duration::from_secs(30));
        assert!(matches!(saved, Ok(Input::BugSaved(Ok(())))), "{saved:?}");

        let directory = std::fs::read_dir(&reports)
            .expect("saved reports")
            .map(|entry| entry.expect("report entry").path())
            .find(|path| {
                std::fs::read_to_string(path.join("report.md"))
                    .is_ok_and(|text| text.contains(description))
            })
            .expect("saved report");
        let markdown = std::fs::read_to_string(directory.join("report.md")).expect("report text");
        assert_viewport(&markdown, orientation, captured, scale);
        let ui = std::fs::read_to_string(directory.join("ui.json")).expect("report capture");
        let ui: serde_json::Value = serde_json::from_str(&ui).expect("valid JSON");
        assert_eq!(ui["log"]["recording"], "pay-default");
        assert_eq!(ui["log"]["seat"], "you");
        assert_eq!(ui["log"]["at"], at_ms, "the clock the table froze at: {ui}");
        let page = &ui["page"];
        assert_eq!(page["width"], f64::from(captured.width));
        assert_eq!(page["height"], f64::from(captured.height));
        assert_eq!(page["scale"], f64::from(scale));
    }
}

/// Collects saves and filing outcomes together because either thread can print first.
fn saved_reports(output: &mut impl BufRead) -> [PathBuf; 2] {
    let saved = format!("{SAVED} ");
    let finished = format!("{FINISHED} ");
    let mut reports = Vec::new();
    let mut filed = Vec::new();

    for line in output.lines() {
        let line = line.expect("read the app's output");
        if let Some(folder) = line.strip_prefix(&saved) {
            reports.push(PathBuf::from(folder));
        }
        if let Some(outcome) = line.strip_prefix(&finished) {
            let (id, status) = outcome
                .split_once(' ')
                .expect("report ID and filing outcome");
            assert_eq!(status, "ok", "filing report {id}");
            filed.push(id.to_owned());
        }
        if reports.len() == 2 && filed.len() == 2 {
            break;
        }
    }

    let reports: [PathBuf; 2] = reports.try_into().expect("the app saves two reports");
    let mut expected = reports.each_ref().map(|folder| report_id(folder));
    expected.sort_unstable();
    filed.sort_unstable();
    assert_eq!(filed, expected, "one filing outcome per saved report");
    reports
}

fn assert_report_files(root: &Path, folder: &Path) {
    assert_eq!(folder.parent(), Some(root), "{}", folder.display());
    for file in [
        "report.md",
        "screenshot.png",
        "window.png",
        "tree.txt",
        "frames.jsonl",
        "fixture.json",
        "ui.json",
        "journal.jsonl",
    ] {
        assert!(
            folder.join(file).is_file(),
            "{file} is in {}",
            folder.display()
        );
    }
}

/// Checks that opening the report froze the replay at the captured moment.
fn assert_replay_moment(saved_ui: &str) {
    let ui: serde_json::Value = serde_json::from_str(saved_ui).expect("ui.json is JSON");
    let log = &ui["log"];
    assert_eq!(log["client"], "Beryl", "{ui}");
    assert_eq!(log["recording"], "pay-default", "{ui}");
    assert_eq!(log["seat"], "you", "{ui}");
    assert_eq!(
        log["ended"], false,
        "pay-default plays for longer than 1000 ms: {ui}"
    );
    let at = log["at"]
        .as_u64()
        .expect("`at` is a whole number of milliseconds");
    // The run is on the wall clock, so a loaded machine can draw the frame that handles the key
    // long after 1000 ms and no upper bound holds. Only the lower bound is certain: the key is not
    // given earlier. That the report records the clock it froze at, to the millisecond, is checked
    // with explicit clocks in `a_replayed_report_keeps_the_orientation_and_scale_of_its_frozen_frame`.
    assert!(
        at >= 1000,
        "frozen after the script pressed Cmd+B at 1000 ms: {ui}"
    );
}

/// Checks that the report says the window was `orientation`, `captured` points at `scale`.
fn assert_viewport(markdown: &str, orientation: &str, captured: Size, scale: f32) {
    let viewport = format!(
        "{orientation}, {}×{} points at {scale}× scale",
        captured.width, captured.height
    );
    assert!(
        markdown.contains(&format!("viewport: {viewport}\n")),
        "{markdown}"
    );
    assert!(
        markdown.contains(&format!("- Viewport: {viewport}\n")),
        "{markdown}"
    );
}

/// Stands in for `uv`, checking that the app's report is already on disk when filing starts.
fn stub_filing(command: &mut Command, checkout: &Path) {
    write_filing_stub(checkout);
    // Keep an installed uv.exe out of the app's search path so filing reaches the stub.
    command
        .env("PATH", checkout)
        .env("BERYL_FILE_BUGS", checkout);
}

#[cfg(unix)]
fn write_filing_stub(checkout: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let uv = checkout.join("uv");
    std::fs::write(
        &uv,
        r#"#!/bin/sh
set -eu
report="$BERYL_BUGS/${10}"
for file in report.md window.png; do
    if [ ! -f "$report/$file" ]; then
        printf 'report file missing when filing started: %s\n' "$report/$file" >&2
        exit 1
    fi
done
printf '%s\n' "$@" > "filed-${10}"
"#,
    )
    .expect("write the filing stub");
    std::fs::set_permissions(uv, std::fs::Permissions::from_mode(0o755))
        .expect("make the stub executable");
}

#[cfg(windows)]
fn write_filing_stub(checkout: &Path) {
    let script = r#"@echo off
setlocal EnableExtensions DisableDelayedExpansion
shift /1
set "report_id=%~9"
for %%f in (report.md window.png) do (
    if not exist "%BERYL_BUGS%\%report_id%\%%f" (
        >&2 echo Missing report file %%f when filing started
        exit /b 1
    )
)
(
    for %%a in (%*) do echo %%a
) > "filed-%report_id%"
exit /b %errorlevel%
"#;
    std::fs::write(checkout.join("uv.cmd"), script.replace('\n', "\r\n"))
        .expect("write the filing stub");
}

fn report_id(report: &Path) -> &str {
    report
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .expect("a UTF-8 report ID")
}

fn assert_filing(checkout: &Path, report: &Path) {
    let report_id = report_id(report);
    let marker = checkout.join(format!("filed-{report_id}"));
    let invocation = std::fs::read_to_string(marker).expect("the app asks to file the report");
    assert_eq!(
        invocation.lines().collect::<Vec<_>>(),
        [
            "run",
            "--quiet",
            "--no-sync",
            "--project",
            "tools",
            "by",
            "bugs",
            "file",
            "--",
            report_id,
        ]
    );
}
