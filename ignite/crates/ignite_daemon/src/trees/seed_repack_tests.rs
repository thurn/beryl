//! Each test builds a small repository whose first-parent line is a cloud tree's history and
//! decides with a fake mirror that holds the packs of the commits it names.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;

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
