//! The games ledger and the bug report writer report a write they cannot make as a failed write
//! of their kind (`journal::write_failed`), return the failure where they have a caller to
//! return it to, and do not panic. Each test makes the folder unwritable by putting a regular
//! file where a folder must be, and finds its own journal record by that file's path, which the
//! record's error names, so tests running meanwhile do not mix.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use serde_json::json;
use vellum_session::bugs::{self, BugReport, Images, PageInfo};
use vellum_session::journal;
use vellum_session::{Seat, Sessions, StartGame, Status, StopsSetting};

/// Whether a failed write of `kind` has been reported whose error mentions `path`.
fn reported(kind: &str, path: &Path) -> bool {
    let needle = path.display().to_string();
    journal::recent(journal::CAPACITY).iter().any(|record| {
        record.source == "write"
            && record.data["kind"] == kind
            && record.data["error"]
                .as_str()
                .is_some_and(|error| error.contains(&needle))
    })
}

/// A path under a regular file, which no folder or file can be created at.
fn blocked(directory: &Path) -> std::path::PathBuf {
    let file = directory.join("file");
    std::fs::write(&file, b"not a folder").unwrap();
    file.join("inside")
}

fn report() -> BugReport {
    BugReport {
        description: "Test report".to_owned(),
        ai: false,
        snapshot: None,
        region: None,
        page: PageInfo {
            url: "/#/game".to_owned(),
            width: 1440.0,
            height: 900.0,
            scale: 1.0,
        },
        ui_log: json!([]),
        updates: Vec::new(),
        spec: None,
        spec_viewer: false,
        playground: None,
        manual: None,
    }
}

#[test]
fn a_ledger_that_cannot_be_written_is_reported_and_the_game_goes_on() {
    let directory = tempfile::tempdir().unwrap();
    let ledger = blocked(directory.path()).join("games.jsonl");
    let (send, views) = channel();
    let sessions = Sessions::new(&vellum_cards::CARDS, None, move |update| {
        let _ = send.send(update);
    })
    .with_ledger(ledger.clone());
    let start = StartGame {
        format: vellum_session::Format::CONSTRUCTED,
        seed: 11,
        decks: [7, 8].map(|n| vec![(n, "Island".to_owned())]).into(),
        human: Some(Seat::P0),
        agents: StartGame::others(2, Some(Seat::P0), "random"),
        stops: StopsSetting::SMART,
        sideboards: Vec::new(),
    };
    let session = sessions.start_game(&start, None).unwrap();
    loop {
        let update = views
            .recv_timeout(Duration::from_secs(120))
            .expect("the session appears hung: it emitted no view within 120 s");
        if let Status::Deciding { .. } = update.view.status {
            sessions.concede(session).unwrap();
        }
        if matches!(update.view.status, Status::Over { .. }) {
            break;
        }
    }
    assert!(reported("ledger", &ledger));
}

#[test]
fn a_checkpoint_that_cannot_be_written_is_reported_and_the_report_is_still_saved() {
    let directory = tempfile::tempdir().unwrap();
    // The ledger's folder holds a file where the checkpoint's temporary file must go: it is
    // made read-only on unix. Elsewhere the test has nothing to make unwritable.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = directory.path().join("ledger");
        std::fs::create_dir(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::File::create(folder.join("probe")).is_ok() {
            // Running as a user that ignores permissions (root): nothing can be made unwritable.
            return;
        }
        let ledger = folder.join("games.jsonl");
        let sessions =
            Sessions::new(&vellum_cards::CARDS, None, |_| {}).with_ledger(ledger.clone());
        let saved = bugs::write(
            &directory.path().join("bugs"),
            &report(),
            &Images::default(),
            &sessions,
            &bugs::Environment::current(),
        );
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(saved.is_ok());
        assert!(reported("ledger", &ledger));
    }
}

#[test]
fn a_bug_report_that_cannot_be_written_is_returned_and_reported() {
    let directory = tempfile::tempdir().unwrap();
    let bugs_dir = blocked(directory.path());
    let sessions = Sessions::new(&vellum_cards::CARDS, None, |_| {});
    let saved = bugs::write(
        &bugs_dir,
        &report(),
        &Images::default(),
        &sessions,
        &bugs::Environment::current(),
    );
    assert!(saved.is_err());
    assert!(reported("bug", &bugs_dir));
}

#[test]
fn a_bug_report_is_published_whole_and_leaves_no_staging_folder() {
    let directory = tempfile::tempdir().unwrap();
    let sessions = Sessions::new(&vellum_cards::CARDS, None, |_| {});
    let saved = bugs::write(
        directory.path(),
        &report(),
        &Images::default(),
        &sessions,
        &bugs::Environment::current(),
    )
    .unwrap();
    assert!(Path::new(&saved.path).join("report.md").exists());
    let names: Vec<_> = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        names
            .iter()
            .all(|name| !name.starts_with(".tmp-incomplete"))
    );
}
