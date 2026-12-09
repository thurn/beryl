//! The sweep at start removes only an old encoder's faces, temporary files older than a day and
//! frame logs older than fourteen days, and leaves replays and the `unreadable` folder alone.

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use vellum_assets::ENCODER_VERSION;
use vellum_client::app::sweep::sweep;
use vellum_host::Scans;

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
        frames.join("1000-1.jsonl"),
    ];
    let kept = [
        scans.faces.join(format!("{current}/board/full/x.face")),
        scans
            .faces
            .join(format!("{current}/board/full/y.face.part-1-3")),
        scans.art.join("v1/a.jpg"),
        scans.art.join("v1/b.jpg.8.part"),
        replays.join("game.json"),
        replays.join("unreadable/bad.json"),
        frames.join("2000-1.jsonl"),
    ];
    let old_saves = [
        replays.join("old.json"),
        replays.join("game.partial"),
        replays.join("unreadable/bad.json.part"),
        data.join("ledger.json.part"),
        data.join("decks/deck.json"),
        data.join("tables/save.jsonl"),
        frames.join("unrecognized.jsonl"),
    ];
    for path in &gone {
        file(
            path,
            if path.ends_with("1000-1.jsonl") {
                15 * DAY
            } else {
                old
            },
        );
    }
    for path in &kept {
        file(path, Duration::ZERO);
    }
    for path in &old_saves {
        file(path, 30 * DAY);
    }

    sweep(&scans, &frames, SystemTime::now());

    for path in &gone {
        assert!(!path.exists(), "{} should be removed", path.display());
    }
    assert!(
        !scans.faces.join("v0").exists(),
        "the old encoder's folder goes"
    );
    for path in kept.iter().chain(&old_saves) {
        assert!(path.exists(), "{} should stay", path.display());
    }
}

#[cfg(unix)]
#[test]
fn a_cache_path_linked_to_player_data_is_left_alone() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let scan_partial = data.join("game.partial");
    let old_face_dir = data.join("v0/save.jsonl");
    file(&scan_partial, 30 * DAY);
    file(&old_face_dir, 30 * DAY);

    let scans = Scans::in_dir(&root.path().join("cache"));
    let frames = root.path().join("frames");
    fs::create_dir_all(scans.art.parent().unwrap()).unwrap();
    for dir in [&scans.art, &scans.faces, &frames] {
        symlink(&data, dir).unwrap();
    }

    assert_eq!(sweep(&scans, &frames, SystemTime::now()), 0);
    assert!(scan_partial.is_file());
    assert!(old_face_dir.is_file());
}
