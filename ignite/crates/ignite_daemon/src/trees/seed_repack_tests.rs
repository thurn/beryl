//! Each test builds a small repository whose first-parent line is a cloud tree's history and
//! decides with a fake mirror that holds the packs of the commits it names.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread;

use super::*;

const URL: &str = "https://mirror.example";
const PATHS: [&str; 1] = ["engine/crates/**"];

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A repository with one commit per entry of `files`, each writing that file; returns its path
/// and the commits, oldest first.
fn history(name: &str, files: &[&str]) -> (PathBuf, Vec<Commit>) {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-repack-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "--quiet", "-b", "main"]);
    git(&dir, &["config", "user.name", "Test"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    let mut commits = Vec::new();
    for (n, file) in files.iter().enumerate() {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{n}")).unwrap();
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "--quiet", "-m", &format!("commit {n}")]);
        commits.push(Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap());
    }
    (dir, commits)
}

/// Decides for the checkout at `dir` with a mirror holding the packs of `packed`, and returns
/// the commit taken, if any, with every address the decision read.
fn decide(dir: &Path, recorded: &Commit, packed: &[&Commit]) -> (Option<Commit>, Vec<String>) {
    let read = RefCell::new(Vec::new());
    let fetch = |url: &str| {
        read.borrow_mut().push(url.to_owned());
        packed.iter().find_map(|commit| {
            let name = format!("cloud-target-{commit}.tar.zst");
            (url == format!("{URL}/{name}.parts")).then(|| format!("{name}.part-00 10\n"))
        })
    };
    let paths: Vec<String> = PATHS.map(str::to_owned).to_vec();
    let choice = choose(URL, dir, Some(recorded), &paths, &fetch).unwrap();
    let taken = match choice {
        Choice::Take(found) => Some(found.commit),
        Choice::Keep(_) => None,
    };
    (taken, read.into_inner())
}

#[test]
fn the_pack_already_unpacked_is_kept() {
    let (dir, c) = history("same", &["engine/crates/a/lib.rs", "src/work.rs"]);
    let (taken, read) = decide(&dir, &c[0], &[&c[0]]);
    assert_eq!(taken, None);
    // Only the worker's own commit is looked up: the search stops at the unpacked pack.
    assert_eq!(
        read,
        vec![format!("{URL}/cloud-target-{}.tar.zst.parts", c[1])]
    );
}

#[test]
fn a_newer_pack_with_no_change_under_the_patterns_is_not_taken() {
    let (dir, c) = history(
        "unchanged",
        &["engine/crates/a/lib.rs", "docs/notes.md", "src/work.rs"],
    );
    assert_eq!(decide(&dir, &c[0], &[&c[0], &c[1]]).0, None);
}

#[test]
fn the_newest_pack_after_a_change_under_the_patterns_is_taken() {
    let (dir, c) = history(
        "changed",
        &[
            "engine/crates/a/lib.rs",
            "engine/crates/b/lib.rs",
            "docs/notes.md",
            "docs/more.md",
            "src/work.rs",
        ],
    );
    // The pack of c[3] is newest; the change to engine/crates in c[1] lies between it and the
    // unpacked pack of c[0].
    let (taken, _) = decide(&dir, &c[0], &[&c[0], &c[1], &c[3]]);
    assert_eq!(taken, Some(c[3].clone()));
}

#[test]
fn a_checkout_at_its_packs_commit_reads_nothing() {
    let (dir, c) = history("at-pack", &["engine/crates/a/lib.rs"]);
    let (taken, read) = decide(&dir, &c[0], &[&c[0]]);
    assert_eq!((taken, read), (None, Vec::new()));
}

#[test]
fn a_tree_with_no_unpacked_pack_takes_none() {
    let (dir, _) = history(
        "unrecorded",
        &["engine/crates/a/lib.rs", "engine/crates/a/x.rs"],
    );
    let fetch = |_: &str| -> Option<String> { panic!("nothing is looked up") };
    let choice = choose(URL, &dir, None, &[], &fetch).unwrap();
    assert!(matches!(choice, Choice::Keep(_)), "{choice:?}");
    assert_eq!(recorded(&dir), None);
}

#[test]
fn refresh_uses_the_recent_index_and_stops_at_the_recorded_pack() {
    use super::super::lookup::{RECENT, name};

    let files = vec!["engine/crates/a/lib.rs"; 40];
    let (dir, commits) = history("indexed", &files);
    let pack = &commits[1];
    let address = format!("{URL}/{}.parts", name(pack));
    let read = RefCell::new(Vec::new());
    let fetch = |url: &str| {
        read.borrow_mut().push(url.to_owned());
        if url == address {
            Some(format!("{}.part-00 10\n", name(pack)))
        } else if url == format!("{URL}/{RECENT}") {
            Some(format!("{pack}\n"))
        } else {
            None
        }
    };
    let paths = PATHS.map(str::to_owned);
    let choice = choose(URL, &dir, Some(&commits[0]), &paths, &fetch).unwrap();
    assert!(matches!(choice, Choice::Take(found) if &found.commit == pack && found.behind == 38));
    let reads = read.take();
    assert_eq!(reads.len(), 33);
    assert_eq!(reads.last(), Some(&address));

    let choice = choose(URL, &dir, Some(pack), &paths, &fetch).unwrap();
    assert!(matches!(choice, Choice::Keep(_)));
    assert!(!read.into_inner().contains(&address));
}

/// Write a pack with one target directory and a disk admission size that fits the test tree.
fn local_pack(source: &Path, commit: &Commit, checkout: &Path) -> String {
    use super::super::MANIFEST;
    use super::super::lookup::name;

    fs::create_dir_all(source.join("out/debug/incremental")).unwrap();
    fs::write(source.join("out/debug/incremental/new"), "new pack").unwrap();
    let manifest = serde_json::json!({
        "version": 1,
        "commit": commit.as_str(),
        "root": source,
        "cargo_home": cargo_home().unwrap(),
        "rustc": rustc_version(checkout).unwrap(),
        "times": [],
        "sizes": [["out", 4096]],
    });
    fs::write(source.join(MANIFEST), manifest.to_string()).unwrap();

    let output = Command::new("sh")
        .current_dir(source)
        .env("COPYFILE_DISABLE", "1")
        .args([
            "-c",
            "tar --format ustar -c -f - cloud-pack.json out | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let name = name(commit);
    let part = format!("{name}.part-00");
    fs::write(source.join(&part), &output.stdout).unwrap();
    fs::write(
        source.join(format!("{name}.parts")),
        format!("{part} {}\n", output.stdout.len()),
    )
    .unwrap();
    format!("file://{}", source.display())
}

fn start_refresh(
    trees: &Trees,
    tree: &TreeId,
    url: &str,
) -> (
    Arc<crate::steps::Activity>,
    thread::JoinHandle<Result<Outcome, String>>,
) {
    let steps = crate::steps::Steps::new(Arc::new(ignite_core::time::SystemClock));
    let work = steps.begin(
        crate::steps::Kind::Verb("check".to_owned()),
        crate::steps::Work::default(),
    );
    let refresh = {
        let (trees, tree, url, work) = (trees.clone(), tree.clone(), url.to_owned(), work.clone());
        thread::spawn(move || {
            let _entered = work.enter();
            // The test's checkout is in the temporary folder, whose volume can be nearly full
            // on a working machine, and the pack's free-space check must not fail it there.
            let plenty = |_: &Path| Some(1 << 40);
            trees.refresh_cloud_pack_with(
                &tree,
                &url,
                &["a.txt".to_owned()],
                &super::super::fetch,
                &plenty,
            )
        })
    };
    while work.waits().is_empty() {
        assert!(!refresh.is_finished(), "{:?}", refresh.join());
        thread::yield_now();
    }
    (work, refresh)
}

#[test]
fn refresh_waits_for_a_cargo_reader_and_can_be_cancelled() {
    use crate::trees::{CHECKOUT_TREE, command_lock, tests::Fixture};

    let fixture = Fixture::checkout_only(2);
    let checkout = &fixture.repo;
    let tree = TreeId::new(CHECKOUT_TREE).unwrap();
    let prior = git(checkout, &["rev-parse", "HEAD^"]);
    fs::write(super::super::record_file(checkout), format!("{prior}\n")).unwrap();
    let head = refs::head(checkout).unwrap();
    let url = local_pack(&checkout.with_file_name("mirror"), &head, checkout);
    let old = checkout.join("out/debug/incremental/old");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "old pack").unwrap();

    // A Cargo command launched by the supervisor holds this shared lock until it exits.
    let cargo = command_lock(checkout).unwrap();
    cargo.lock_shared().unwrap();
    let generation = cargo.metadata().unwrap().len();

    let (work, refresh) = start_refresh(&fixture.trees, &tree, &url);
    work.request_stop().unwrap();
    let stopped = refresh.join().unwrap().unwrap_err();
    assert!(stopped.contains("stopped waiting to unpack"), "{stopped}");
    assert!(work.waits().is_empty());
    assert!(!Seeding::involves(checkout));
    assert_eq!(recorded(checkout).unwrap().as_str(), prior);

    let (_, refresh) = start_refresh(&fixture.trees, &tree, &url);
    assert!(!staging(checkout).exists());
    assert_eq!(fs::read_to_string(&old).unwrap(), "old pack");
    // The build finishes reading the old pack before it releases the command lock.
    drop(cargo);

    let unpacked = refresh.join().unwrap().unwrap();
    assert!(matches!(unpacked, Outcome::Unpacked { commit, .. } if commit == head));
    let next_cargo = command_lock(checkout).unwrap();
    next_cargo.try_lock_shared().unwrap();
    assert!(next_cargo.metadata().unwrap().len() > generation);
    assert!(!old.exists());
    let new = checkout.join("out/debug/incremental/new");
    assert_eq!(fs::read_to_string(new).unwrap(), "new pack");
    assert_eq!(recorded(checkout), Some(head));
}
