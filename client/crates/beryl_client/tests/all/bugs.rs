//! Bug reports: an app replaying `pay-default` with no window, driven to press Cmd+B, take the
//! whole window, describe the bug and submit it, writes a report folder into `$BERYL_BUGS` with
//! the picture of the frozen frame, its element tree, the frame log, the latest views, the
//! recording's moment in `ui.json` and the files every report holds. With local filing enabled,
//! it also hands that report's ID to the filing command.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use beryl_client::bugs::SAVED;
use beryl_session::bugs::filing::FINISHED;
use kit_ui::input::Size;

/// The app, stopped when dropped.
struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Submits two reports after the replay starts. Only the first Cmd+B has a time, because the
/// frozen moment is checked. Each `still` waits for the report to finish capturing, or for the
/// save and the "Saved" notice to end, so that a slow machine cannot press Cmd+B while the first
/// report is still open, which does nothing. The last line keeps the run going while they are
/// saved and filed. It bounds a missing save or filing outcome by closing stdout.
const SCRIPT: &str = "\
at 1000ms key Cmd+B
still
key space
still
type field \"description\" \"the pay bar never filled\"
press button \"Submit\"
still
key Cmd+B
still
key space
still
type field \"description\" \"another report in this run\"
press button \"Submit\"
at 60000ms move 10,10
";

#[test]
fn a_report_saved_from_a_replay_holds_the_picture_the_tree_and_the_logs() {
    let temp = std::env::temp_dir().join(format!("client bugs {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("a temporary folder");
    let bugs = temp.join("bugs");
    let script = temp.join("report.drive");
    std::fs::write(&script, SCRIPT).expect("the script is written");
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
