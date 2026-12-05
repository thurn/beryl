//! The sweep at start removes only an old encoder's faces, temporary files older than a day and
//! frame logs older than fourteen days, and leaves replays and the `unreadable` folder alone.

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use beryl_assets::ENCODER_VERSION;
use beryl_client::app::sweep::sweep;
use beryl_host::Scans;

const DAY: Duration = Duration::from_hours(24);

fn file(path: &Path, age: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    File::create(path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

#[test]
fn only_old_encoders_old_partial_files_and_old_frame_logs_go() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let scans = Scans::in_dir(&root.join("cache"));
    let (data, frames) = (root.join("data"), root.join("cache/frames"));
    let replays = data.join("replays");
    let current = format!("v{ENCODER_VERSION}");
    let old = 2 * DAY;
    let gone = [
        scans.faces.join("v0/board/a.face"),
        scans
            .faces
            .join(format!("{current}/board/full/x.face.part-1-2")),
        scans.faces.join(format!("{current}/x.partial")),
        scans.art.join("v1/a.jpg.7.part"),
        replays.join("game.json.part"),
        replays.join("game.partial"),
        data.join("ledger.json.part"),
        frames.join("old.jsonl"),
    ];
    let kept = [
        scans.faces.join(format!("{current}/board/full/x.face")),
        scans
            .faces
            .join(format!("{current}/board/full/y.face.part-1-3")),
        scans.art.join("v1/a.jpg"),
        scans.art.join("v1/b.jpg.8.part"),
        replays.join("game.json"),
        replays.join("old.json"),
        replays.join("unreadable/bad.json"),
        replays.join("unreadable/bad.json.part"),
        frames.join("fresh.jsonl"),
    ];
    for path in &gone {
        file(
            path,
            if path.ends_with("old.jsonl") {
                15 * DAY
            } else {
                old
            },
        );
    }
    for path in &kept {
        let aged = path.ends_with("old.json") || path.to_string_lossy().contains("unreadable");
        file(path, if aged { 30 * DAY } else { Duration::ZERO });
    }

    sweep(&scans, &data, &replays, &frames, SystemTime::now());

    for path in &gone {
        assert!(!path.exists(), "{} should be removed", path.display());
    }
    assert!(
        !scans.faces.join("v0").exists(),
        "the old encoder's folder goes"
    );
    for path in &kept {
        assert!(path.exists(), "{} should stay", path.display());
    }
}
