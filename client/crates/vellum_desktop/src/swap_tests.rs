use std::path::{Path, PathBuf};

use super::*;

const OLD: &str = "0000000old";
const NEW: &str = "0000000new";
const SECOND: u64 = 1_000_000_000;

/// A folder under the system's temporary folder, deleted when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let path =
            std::env::temp_dir().join(format!("vellum-desktop-swap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A client of the fake library: a number, and the version it runs.
#[derive(Debug)]
struct Client {
    id: u32,
}

/// A library that records every call, and fails where it is told to.
struct Fake {
    current_file: PathBuf,
    calls: Vec<String>,
    generation: u64,
    next_id: u32,
    /// The version whose load, start or attach fails, as `"load new"`.
    fail: Option<String>,
    /// Clients that report failure.
    failed: Vec<u32>,
    /// Whether every client fails to start.
    fail_starts: bool,
}

impl Fake {
    fn new(layout: &Layout) -> Fake {
        Fake {
            current_file: layout.current_file(),
            calls: Vec::new(),
            generation: 0,
            next_id: 1,
            fail: None,
            failed: Vec::new(),
            fail_starts: false,
        }
    }

    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }

    /// The version's name: its folder's, or "seed" for the folder outside the update folder.
    fn name(version: &Located) -> String {
        let dir = version.version_dir.as_deref().unwrap_or(Path::new("seed"));
        let name = dir.file_name().unwrap().to_string_lossy();
        name.trim_start_matches('0').to_owned()
    }

    fn check(&self, call: &str) -> Result<(), String> {
        if self.fail.as_deref() == Some(call) {
            Err(format!("{call} failed"))
        } else {
            Ok(())
        }
    }
}

impl Library for Fake {
    type Loaded = String;
    type Client = Client;

    fn handoff(&mut self, client: &mut Client) -> Option<Vec<u8>> {
        self.calls.push(format!("handoff {}", client.id));
        (!self.failed.contains(&client.id)).then(|| format!("from {}", client.id).into_bytes())
    }

    fn close(&mut self, client: &mut Client) {
        let pending = Current::read(&self.current_file)
            .unwrap()
            .and_then(|current| current.pending);
        let pending = pending
            .as_deref()
            .map_or("-", |p| p.trim_start_matches('0'));
        self.calls
            .push(format!("close {} (pending {pending})", client.id));
    }

    fn advance(&mut self) -> u64 {
        self.generation += 1;
        self.calls.push(format!("advance to {}", self.generation));
        self.generation
    }

    fn load(&mut self, version: &Version) -> Result<String, String> {
        let name = Fake::name(&version.located);
        assert_eq!(
            version.located.library.parent(),
            version.located.version_dir.as_deref()
        );
        let call = format!("load {name}");
        self.calls.push(call.clone());
        self.check(&call)?;
        Ok(name)
    }

    fn start(
        &mut self,
        loaded: String,
        _version: &Version,
        handoff: Option<&[u8]>,
        generation: u64,
    ) -> Result<Client, String> {
        let handoff = handoff.map_or("none".into(), |bytes| {
            String::from_utf8_lossy(bytes).into_owned()
        });
        let call = format!("start {loaded}");
        self.calls.push(format!(
            "{call} (handoff {handoff}, generation {generation}) as {}",
            self.next_id
        ));
        self.check(&call)?;
        if self.fail_starts {
            return Err("no client".into());
        }
        self.next_id += 1;
        Ok(Client {
            id: self.next_id - 1,
        })
    }

    fn attach(&mut self, client: &mut Client) -> Result<(), String> {
        self.calls.push(format!("attach {}", client.id));
        self.check(&format!("attach {}", client.id))
    }

    fn failed(&mut self, client: &mut Client) -> bool {
        self.failed.contains(&client.id)
    }
}

/// An update folder in which `OLD` is current and `NEW` is downloaded, with a swapper running
/// `OLD` as client 0.
fn setup(scratch: &Scratch) -> (Layout, Swapper, Fake, Client) {
    let layout = Layout::new(&scratch.0);
    for (sha, serial) in [(OLD, 40), (NEW, 41)] {
        let dir = layout.version(sha);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!(
            r#"{{"format": 1, "serial": {serial}, "sha": "{sha}", "built_at": "2026-12-01T00:00:00Z",
                "platform": "macos-arm64", "interface": [1, 0], "save_format": 1, "files": []}}"#
        );
        std::fs::write(layout.manifest(sha), manifest).unwrap();
    }
    current(OLD, None, &[], 40)
        .write(&layout.current_file())
        .unwrap();
    let dir = layout.version(OLD);
    let running = Version {
        source: Source::Version(OLD.into()),
        located: Located {
            library: dir.join(LIBRARY),
            version_dir: Some(dir),
        },
        commit: Some(OLD.into()),
    };
    let swapper = Swapper::new(layout.clone(), running, None);
    let fake = Fake::new(&layout);
    (layout, swapper, fake, Client { id: 0 })
}

fn current(sha: &str, previous: Option<&str>, bad: &[&str], serial: u64) -> Current {
    let mut current = Current::new(sha.into(), serial, "public".into());
    current.previous = previous.map(Into::into);
    current.bad = bad.iter().map(|&bad| bad.to_owned()).collect();
    current
}

fn read(layout: &Layout) -> Current {
    Current::read(&layout.current_file()).unwrap().unwrap()
}

fn swap(swapper: &mut Swapper, fake: &mut Fake, client: &mut Client) -> Result<(), String> {
    swapper.request(fake, client, Kind::Swap(NEW.into()), 5 * SECOND)
}

#[test]
fn a_swap_hands_off_writes_pending_closes_and_starts_the_new_library_on_the_window() {
    let scratch = Scratch::new("order");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    assert_eq!(
        fake.take(),
        [
            "handoff 0",
            "close 0 (pending new)",
            "advance to 1",
            "load new",
            "start new (handoff from 0, generation 1) as 1",
            "attach 1",
        ]
    );
    assert_eq!(client.id, 1);
    assert!(swapper.on_trial());
    assert_eq!(read(&layout).pending.as_deref(), Some(NEW));
}

#[test]
fn the_new_version_becomes_current_after_drawing_for_ten_seconds() {
    let scratch = Scratch::new("commit");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    let first = 6 * SECOND;
    for at in [first, first + SECOND, first + TRIAL_NS - 1] {
        swapper
            .after_frame(&mut fake, &mut client, Some(at))
            .unwrap();
        assert_eq!(read(&layout).current, OLD, "still on trial at {at}");
        assert_eq!(read(&layout).pending.as_deref(), Some(NEW));
    }
    swapper
        .after_frame(&mut fake, &mut client, Some(first + TRIAL_NS))
        .unwrap();
    assert_eq!(read(&layout), current(NEW, Some(OLD), &[], 41));
    assert!(!swapper.on_trial());
    assert_eq!(
        fake.take().len(),
        6,
        "a commit makes no call to the library"
    );
}

#[test]
fn frames_that_drew_nothing_neither_start_nor_finish_the_trial() {
    let scratch = Scratch::new("skipped");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    // Twenty seconds of frame calls whose draw or present was skipped: no first frame is
    // recorded, so the trial's ten seconds have not begun.
    for second in 6..=26 {
        swapper.after_frame(&mut fake, &mut client, None).unwrap();
        assert!(
            swapper.on_trial(),
            "still on trial after skipped draw {second}"
        );
    }
    assert_eq!(read(&layout).current, OLD);
    let first = 27 * SECOND;
    swapper
        .after_frame(&mut fake, &mut client, Some(first))
        .unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(first + TRIAL_NS - 1))
        .unwrap();
    // Skipped draws after the interval has passed do not promote: only a drawn frame does.
    swapper.after_frame(&mut fake, &mut client, None).unwrap();
    assert!(swapper.on_trial());
    assert_eq!(read(&layout).pending.as_deref(), Some(NEW));
    swapper
        .after_frame(&mut fake, &mut client, Some(first + TRIAL_NS))
        .unwrap();
    assert_eq!(read(&layout), current(NEW, Some(OLD), &[], 41));
    assert!(!swapper.on_trial());
}

#[test]
fn a_client_that_fails_without_drawing_falls_back() {
    let scratch = Scratch::new("skipped-failed");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    swapper.after_frame(&mut fake, &mut client, None).unwrap();
    fake.failed.push(client.id);
    fake.take();
    swapper.after_frame(&mut fake, &mut client, None).unwrap();
    assert!(!swapper.on_trial());
    assert_eq!(client.id, 2, "the old version started again");
    let current = read(&layout);
    assert_eq!(current.current, OLD);
    assert!(current.pending.is_none());
    assert!(current.is_bad(NEW));
}

/// A swapper started on `NEW`, which the launch guard wrote as `pending` over `OLD`.
fn launched_on_trial(scratch: &Scratch) -> (Layout, Swapper, Fake, Client) {
    let (layout, _, fake, client) = setup(scratch);
    let mut written = current(OLD, None, &[], 40);
    written.pending = Some(NEW.into());
    written.write(&layout.current_file()).unwrap();
    let dir = layout.version(NEW);
    let running = Version {
        source: Source::Version(NEW.into()),
        located: Located {
            library: dir.join(LIBRARY),
            version_dir: Some(dir),
        },
        commit: Some(NEW.into()),
    };
    let swapper = Swapper::new(layout.clone(), running, None);
    (layout, swapper, fake, client)
}

#[test]
fn a_version_on_trial_since_launch_becomes_current_after_drawing_for_ten_seconds() {
    let scratch = Scratch::new("launch-trial");
    let (layout, mut swapper, mut fake, mut client) = launched_on_trial(&scratch);
    assert!(swapper.on_trial());
    swapper
        .after_frame(&mut fake, &mut client, Some(SECOND))
        .unwrap();
    assert_eq!(read(&layout).pending.as_deref(), Some(NEW));
    swapper
        .after_frame(&mut fake, &mut client, Some(SECOND + TRIAL_NS))
        .unwrap();
    assert_eq!(read(&layout), current(NEW, Some(OLD), &[], 41));
    assert!(!swapper.on_trial());
    assert!(
        fake.take().is_empty(),
        "a commit makes no call to the library"
    );
}

#[test]
fn a_version_on_trial_since_launch_that_fails_falls_back_to_current() {
    let scratch = Scratch::new("launch-trial-failed");
    let (layout, mut swapper, mut fake, mut client) = launched_on_trial(&scratch);
    fake.failed.push(client.id);
    swapper
        .after_frame(&mut fake, &mut client, Some(SECOND))
        .unwrap();
    assert_eq!(
        fake.take(),
        [
            "handoff 0",
            "close 0 (pending new)",
            "advance to 1",
            "load old",
            "start old (handoff none, generation 1) as 1",
            "attach 1",
        ]
    );
    assert!(!swapper.on_trial());
    let current = read(&layout);
    assert_eq!(current.current, OLD);
    assert!(current.pending.is_none());
    assert!(current.is_bad(NEW));
}

#[test]
fn a_swapper_with_no_trial_recorded_starts_with_none() {
    let scratch = Scratch::new("no-launch-trial");
    let (_, swapper, _, _) = setup(&scratch);
    assert!(!swapper.on_trial());
}

/// Writes `current.json` as [`setup`] does, with the updater's record that it accepted a
/// manifest at serial 50 naming `NEW`, whose folder still holds its manifest at serial 41: a
/// rollback to a commit already on disk.
fn accept_rollback(layout: &Layout) -> vellum_update::Accepted {
    let accepted = vellum_update::Accepted {
        serial: 50,
        sha: NEW.into(),
        manifest: "00".repeat(32),
    };
    let mut written = current(OLD, None, &[], 40);
    written.accepted = Some(accepted.clone());
    written.write(&layout.current_file()).unwrap();
    accepted
}

#[test]
fn a_rollback_to_a_commit_on_disk_records_the_serial_the_updater_accepted() {
    let scratch = Scratch::new("rollback");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    let accepted = accept_rollback(&layout);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(6 * SECOND))
        .unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(6 * SECOND + TRIAL_NS))
        .unwrap();
    let mut expected = current(NEW, Some(OLD), &[], 50);
    expected.accepted = Some(accepted);
    assert_eq!(read(&layout), expected);
}

#[test]
fn a_failed_swap_keeps_the_accepted_manifest() {
    let scratch = Scratch::new("keeps-accepted");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    let accepted = accept_rollback(&layout);
    fake.fail = Some("load new".into());
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    let mut expected = current(OLD, None, &[NEW], 40);
    expected.accepted = Some(accepted);
    assert_eq!(read(&layout), expected);
}

/// Swaps with `fail` failing, and returns the calls after the new library's load.
fn failing(fail: &str) -> (Vec<String>, Current, u32) {
    let scratch = Scratch::new(&fail.replace(' ', "-"));
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    fake.fail = Some(fail.into());
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    assert!(!swapper.on_trial());
    let calls = fake.take().split_off(3);
    (calls, read(&layout), client.id)
}

#[test]
fn a_library_that_does_not_load_is_marked_bad_and_the_old_one_resumes() {
    let (calls, written, id) = failing("load new");
    assert_eq!(
        calls,
        [
            "load new",
            "advance to 2",
            "load old",
            "start old (handoff from 0, generation 2) as 1",
            "attach 1",
        ]
    );
    assert_eq!(written, current(OLD, None, &[NEW], 40));
    assert_eq!(id, 1);
}

#[test]
fn a_library_that_does_not_start_is_marked_bad_and_the_old_one_resumes() {
    let (calls, written, _) = failing("start new");
    assert_eq!(
        calls,
        [
            "load new",
            "start new (handoff from 0, generation 1) as 1",
            "advance to 2",
            "load old",
            "start old (handoff from 0, generation 2) as 1",
            "attach 1",
        ]
    );
    assert_eq!(written, current(OLD, None, &[NEW], 40));
}

#[test]
fn a_client_that_cannot_take_the_window_hands_off_to_the_old_one() {
    let (calls, written, id) = failing("attach 1");
    assert_eq!(
        calls,
        [
            "load new",
            "start new (handoff from 0, generation 1) as 1",
            "attach 1",
            "handoff 1",
            "close 1 (pending new)",
            "advance to 2",
            "load old",
            "start old (handoff from 1, generation 2) as 2",
            "attach 2",
        ]
    );
    assert_eq!(written, current(OLD, None, &[NEW], 40));
    assert_eq!(id, 2);
}

#[test]
fn a_new_version_that_fails_on_trial_is_marked_bad_and_the_old_one_resumes() {
    let scratch = Scratch::new("trial");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(6 * SECOND))
        .unwrap();
    fake.take();
    fake.failed.push(1);
    swapper
        .after_frame(&mut fake, &mut client, Some(7 * SECOND))
        .unwrap();
    assert_eq!(
        fake.take(),
        [
            "handoff 1",
            "close 1 (pending new)",
            "advance to 2",
            "load old",
            "start old (handoff none, generation 2) as 2",
            "attach 2",
        ]
    );
    assert_eq!(read(&layout), current(OLD, None, &[NEW], 40));
    assert!(!swapper.on_trial());
    // The old version is running again, and a later frame changes nothing.
    swapper
        .after_frame(&mut fake, &mut client, Some(30 * SECOND))
        .unwrap();
    assert_eq!(read(&layout), current(OLD, None, &[NEW], 40));
}

#[test]
fn a_failure_with_no_version_to_return_to_ends_the_host() {
    let scratch = Scratch::new("both");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    fake.fail_starts = true;
    let error = swap(&mut swapper, &mut fake, &mut client).unwrap_err();
    assert!(error.contains("no recovery version could start"), "{error}");
    assert_eq!(read(&layout), current(OLD, None, &[NEW], 40));
}

#[test]
fn a_reload_starts_the_same_version_again_and_writes_nothing() {
    let scratch = Scratch::new("reload");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    let before = std::fs::read(layout.current_file()).unwrap();
    swapper
        .request(&mut fake, &mut client, Kind::Reload, 0)
        .unwrap();
    assert_eq!(
        fake.take(),
        [
            "handoff 0",
            "close 0 (pending -)",
            "advance to 1",
            "load old",
            "start old (handoff from 0, generation 1) as 1",
            "attach 1",
        ]
    );
    for at in [SECOND, SECOND + TRIAL_NS] {
        swapper
            .after_frame(&mut fake, &mut client, Some(at))
            .unwrap();
    }
    assert_eq!(std::fs::read(layout.current_file()).unwrap(), before);
}

#[test]
fn a_reload_that_fails_ends_the_host_without_marking_anything_bad() {
    let scratch = Scratch::new("reload-fails");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    fake.fail = Some("load old".into());
    let error = swapper
        .request(&mut fake, &mut client, Kind::Reload, 0)
        .unwrap_err();
    assert!(error.contains("reload"), "{error}");
    assert_eq!(read(&layout), current(OLD, None, &[], 40));
}

#[test]
fn a_swap_to_the_running_version_or_a_bad_name_does_nothing() {
    let scratch = Scratch::new("refused");
    let (_layout, mut swapper, mut fake, mut client) = setup(&scratch);
    for commit in [OLD, "../elsewhere", ""] {
        swapper
            .request(&mut fake, &mut client, Kind::Swap(commit.into()), 0)
            .unwrap();
    }
    assert!(fake.take().is_empty());
}

#[test]
fn a_commit_marked_bad_is_never_loaded_by_swap_or_reload() {
    let scratch = Scratch::new("already-bad");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    current(OLD, None, &[OLD, NEW], 40)
        .write(&layout.current_file())
        .unwrap();
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    let error = swapper
        .request(&mut fake, &mut client, Kind::Reload, 0)
        .unwrap_err();

    assert!(error.contains("marked bad"), "{error}");
    assert!(fake.take().is_empty());
    assert_eq!(client.id, 0);
    assert_eq!(read(&layout).pending, None);
}

#[cfg(unix)]
#[test]
fn a_pending_write_failure_leaves_the_current_client_open() {
    let scratch = Scratch::new("pending-write-fails");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    // The existing file is readable, but an atomic write refuses to replace the symlink.
    let path = layout.current_file();
    let original = path.with_file_name("original.json");
    std::fs::rename(&path, &original).unwrap();
    std::os::unix::fs::symlink(original, path).unwrap();

    swap(&mut swapper, &mut fake, &mut client).unwrap();

    assert_eq!(fake.take(), ["handoff 0"]);
    assert_eq!(client.id, 0);
    assert!(!swapper.on_trial());
    assert_eq!(read(&layout).pending, None);
}

#[test]
fn a_revoked_trial_is_never_promoted() {
    let scratch = Scratch::new("revoked-trial");
    let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
    swap(&mut swapper, &mut fake, &mut client).unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(6 * SECOND))
        .unwrap();

    let mut state = read(&layout);
    state.mark_bad(NEW);
    state.write(&layout.current_file()).unwrap();
    swapper
        .after_frame(&mut fake, &mut client, Some(6 * SECOND + TRIAL_NS))
        .unwrap();

    assert_eq!(swapper.running.commit.as_deref(), Some(OLD));
    assert_eq!(read(&layout), current(OLD, None, &[NEW], 40));
    assert!(!swapper.on_trial());
}

#[test]
fn a_failed_swap_does_not_reload_the_revoked_client() {
    for (name, bad, fallback) in [
        ("fallback-previous", vec![OLD], "previous"),
        ("fallback-seed", vec![OLD, "previous"], "seed"),
    ] {
        let scratch = Scratch::new(name);
        let (layout, mut swapper, mut fake, mut client) = setup(&scratch);
        let seed_dir = scratch.0.join("seed");
        swapper.seed = Some(SeedAnchor {
            library_dir: seed_dir.clone(),
            version_dir: seed_dir,
        });
        current(OLD, Some("previous"), &bad, 40)
            .write(&layout.current_file())
            .unwrap();
        fake.fail = Some("load new".into());

        swap(&mut swapper, &mut fake, &mut client).unwrap();

        let loads: Vec<_> = fake
            .calls
            .iter()
            .filter(|call| call.starts_with("load"))
            .map(String::as_str)
            .collect();
        assert_eq!(loads, ["load new", &format!("load {fallback}")]);
        assert_eq!(client.id, 1);
        assert!(read(&layout).is_bad(NEW));
    }
}

#[test]
fn the_build_info_names_its_commit() {
    let info = r#"{"commit":"0123456789abcdef","save_format":3}"#;
    assert_eq!(build_commit(info).as_deref(), Some("0123456789abcdef"));
    assert_eq!(
        build_commit(r#"{ "commit" : "abc" }"#).as_deref(),
        Some("abc")
    );
    assert_eq!(build_commit(r#"{"save_format":3}"#), None);
    assert!(same_commit("0123456789abcdef", "0123456789abcdef"));
    assert!(same_commit("0123456789abcdef", "0123456"));
    assert!(!same_commit("0123456789abcdef", "012345"));
    assert!(!same_commit("0123456789abcdef", "0123456789abcdee"));
}
