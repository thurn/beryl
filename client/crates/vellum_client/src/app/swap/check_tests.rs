use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

const NEW: &str = "0000000new";
const FORMAT: u32 = 17;

/// A data folder with `NEW` downloaded, its manifest naming `save_format`, and a replay folder
/// holding one save of the game in progress.
struct Folder {
    _dir: tempfile::TempDir,
    base: PathBuf,
    save: PathBuf,
}

fn folder(save_format: u32) -> Folder {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().to_owned();
    let layout = Layout::new(&base);
    std::fs::create_dir_all(layout.version(NEW)).unwrap();
    let manifest = format!(
        r#"{{"format": 1, "serial": 41, "sha": "{NEW}", "built_at": "2026-12-01T00:00:00Z",
            "platform": "macos-arm64", "interface": [2, 9], "save_format": {save_format},
            "files": []}}"#
    );
    std::fs::write(layout.manifest(NEW), manifest).unwrap();
    let replays = base.join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    let save = replays.join("1000.000000000-7.json");
    std::fs::write(&save, "turn 3").unwrap();
    Folder {
        _dir: dir,
        base,
        save,
    }
}

/// A watch over `folder` whose checks answer `answer` and are counted in the returned counter.
fn watch(folder: &Folder, answer: Result<(), String>) -> (InGame, Arc<AtomicU32>) {
    let calls = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&calls);
    let version = Layout::new(&folder.base).version(NEW);
    let checker: Checker = Arc::new(move |copy: &Path, checked: &Path| {
        counted.fetch_add(1, Ordering::SeqCst);
        assert_eq!(checked, version);
        assert_eq!(std::fs::read_to_string(copy).unwrap(), "turn 3");
        answer.clone()
    });
    let replays = folder.base.join("replays");
    (
        InGame::with_checker(&folder.base, replays, FORMAT, checker),
        calls,
    )
}

const DECIDING: Moment = Moment {
    turn: 3,
    deciding: true,
};

/// Steps the watch a second at a time from `clock` at `moment` until the check it started has
/// ended, and returns what the step that saw it end allowed.
fn until_checked(watch: &mut InGame, moment: Moment, mut clock: u64) -> Option<String> {
    for _ in 0..10_000 {
        let (swap, _) = watch.step(NEW, moment, clock);
        if watch.running.is_none() {
            return swap;
        }
        assert_eq!(swap, None, "no swap while the check runs");
        clock += LOOK_NS;
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the check never ended");
}

#[test]
fn a_check_that_passes_allows_the_swap_while_the_save_is_unchanged() {
    let folder = folder(FORMAT);
    let (mut watch, calls) = watch(&folder, Ok(()));
    let (swap, wake) = watch.step(NEW, DECIDING, 0);
    assert_eq!((swap, wake), (None, Wake::At(LOOK_NS)));
    assert_eq!(
        until_checked(&mut watch, DECIDING, LOOK_NS).as_deref(),
        Some(NEW)
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_save_that_changed_after_the_check_waits_for_the_next_turn() {
    let folder = folder(FORMAT);
    let (mut watch, calls) = watch(&folder, Ok(()));
    watch.step(NEW, DECIDING, 0);
    std::fs::write(&folder.save, "turn 3, a spell cast").unwrap();
    assert_eq!(until_checked(&mut watch, DECIDING, LOOK_NS), None);
    let (swap, wake) = watch.step(NEW, DECIDING, 100 * LOOK_NS);
    assert_eq!(
        (swap, wake),
        (None, Wake::Never),
        "no second check in the same turn"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    std::fs::write(&folder.save, "turn 3").unwrap();
    let next = Moment {
        turn: 4,
        deciding: true,
    };
    watch.step(NEW, next, 101 * LOOK_NS);
    assert_eq!(
        until_checked(&mut watch, next, 102 * LOOK_NS).as_deref(),
        Some(NEW)
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "the next turn checks again"
    );
}

#[test]
fn no_check_starts_until_the_player_decides() {
    let folder = folder(FORMAT);
    let (mut watch, calls) = watch(&folder, Ok(()));
    let thinking = Moment {
        turn: 3,
        deciding: false,
    };
    assert_eq!(watch.step(NEW, thinking, 0), (None, Wake::Never));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(watch.running.is_none());
}

#[test]
fn a_failed_check_is_not_tried_again_in_this_run() {
    let folder = folder(FORMAT);
    let (mut watch, calls) = watch(&folder, Err("the turn 2 board differs".into()));
    watch.step(NEW, DECIDING, 0);
    assert_eq!(until_checked(&mut watch, DECIDING, LOOK_NS), None);
    let next = Moment {
        turn: 4,
        deciding: true,
    };
    assert_eq!(watch.step(NEW, next, 100 * LOOK_NS), (None, Wake::Never));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_version_with_another_save_format_is_never_checked() {
    let folder = folder(FORMAT + 1);
    let (mut watch, calls) = watch(&folder, Ok(()));
    assert_eq!(watch.step(NEW, DECIDING, 0), (None, Wake::Never));
    let next = Moment {
        turn: 4,
        deciding: true,
    };
    assert_eq!(watch.step(NEW, next, LOOK_NS), (None, Wake::Never));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
