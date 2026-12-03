//! Each test makes a pack from a small git repository, as the fleet machine would, serves it as
//! a mirror from a temporary directory through a `file://` address, and unpacks it into a clone.

use std::fmt::Write as _;

use super::*;

const RUSTC: &str = "rustc 1.99.0 (abcdef012 2026-11-01)";
const DIRS: [&str; 2] = ["engine/target", "ignite/target"];

/// Nanoseconds since the epoch of a recorded time, well before any file here was written.
const RECORDED: u64 = 1_600_000_000_123_456_789;

fn scratch(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-pack-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(dir: &Path, message: &str) -> Commit {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "--quiet", "-m", message]);
    Commit::new(git(dir, &["rev-parse", "HEAD"])).unwrap()
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn recorded() -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(RECORDED)
}

/// A dependency file as Cargo writes it: each path's length in four little-endian bytes, then
/// the path, with a kind byte before each.
fn dep_info(paths: &[&str]) -> Vec<u8> {
    let mut out = u32::try_from(paths.len()).unwrap().to_le_bytes().to_vec();
    for path in paths {
        out.push(2);
        out.extend_from_slice(&u32::try_from(path.len()).unwrap().to_le_bytes());
        out.extend_from_slice(path.as_bytes());
    }
    out
}

/// A repository, its first commit (the pack's), a mirror and a clone checked out at the second.
struct Fixture {
    mirror: PathBuf,
    clone: PathBuf,
    packed: Commit,
    leased: Commit,
    cargo_home: PathBuf,
}

impl Fixture {
    /// The first commit holds `src/kept.rs`, `src/changed.rs` and `data/cards/a.txt`; the
    /// second changes `src/changed.rs` and adds `data/new/b.txt`. A pack of the first commit is
    /// served unless `serve` is false.
    fn new(name: &str, serve: bool, rustc: &str) -> Fixture {
        let dir = scratch(name);
        let origin = dir.join("donor");
        fs::create_dir_all(&origin).unwrap();
        git(&origin, &["init", "--quiet", "-b", "main"]);
        git(&origin, &["config", "user.name", "Test"]);
        git(&origin, &["config", "user.email", "test@example.com"]);
        write(&origin.join(".gitignore"), "target/\n");
        write(&origin.join("src/kept.rs"), "kept");
        write(&origin.join("src/changed.rs"), "before");
        write(&origin.join("data/cards/a.txt"), "a");
        write(&origin.join("data/new/.keep"), "");
        let packed = commit(&origin, "first");
        let mirror = dir.join("mirror");
        fs::create_dir_all(&mirror).unwrap();
        if serve {
            make_pack(&origin, &dir, &mirror, &packed, rustc);
        }
        write(&origin.join("src/changed.rs"), "after");
        write(&origin.join("data/new/b.txt"), "b");
        let leased = commit(&origin, "second");
        let clone = dir.join("checkout");
        git(
            &dir,
            &["clone", "--quiet", origin.to_str().unwrap(), "checkout"],
        );
        Fixture {
            cargo_home: dir.join("cargo-home"),
            mirror,
            clone,
            packed,
            leased,
        }
    }

    fn unpack(&self, built: Option<&Commit>) -> Result<Outcome, String> {
        let url = format!("file://{}", self.mirror.display());
        let dirs: Vec<String> = DIRS.iter().map(|d| (*d).to_owned()).collect();
        unpack(&Pack {
            url: &url,
            checkout: &self.clone,
            dirs: &dirs,
            rustc: RUSTC,
            cargo_home: &self.cargo_home,
            built,
        })
    }

    /// The checkout's own build, which a skipped pack must leave alone.
    fn own_build(&self) -> PathBuf {
        let file = self.clone.join("engine/target/debug/own.txt");
        write(&file, "own");
        file
    }
}

/// Packs the donor's target directories, which hold a dependency file naming the donor's
/// checkout and its `CARGO_HOME`, with every path git lists and every directory at
/// [`RECORDED`], and serves the pack from `mirror` in two parts.
fn make_pack(donor: &Path, dir: &Path, mirror: &Path, packed: &Commit, rustc: &str) {
    let donor_home = dir.join("donor-cargo-home");
    let fingerprint = donor.join("engine/target/debug/.fingerprint/kept-0123");
    fs::create_dir_all(&fingerprint).unwrap();
    let kept = format!("{}/src/kept.rs", donor.display());
    let registry = format!("{}/registry/src/serde-1.0/lib.rs", donor_home.display());
    fs::write(
        fingerprint.join("dep-lib-kept"),
        dep_info(&[&kept, &registry]),
    )
    .unwrap();
    write(&donor.join("engine/target/debug/libkept.rlib"), "lib");
    write(&donor.join("ignite/target/debug/ignite"), "binary");
    let mut paths: Vec<String> = git(donor, &["ls-files"])
        .lines()
        .map(str::to_owned)
        .collect();
    paths.extend(["", "src", "data", "data/cards", "data/new"].map(str::to_owned));
    paths.sort();
    let times: Vec<(String, u64)> = paths.into_iter().map(|p| (p, RECORDED)).collect();
    let manifest = serde_json::json!({
        "version": 1,
        "commit": packed.as_str(),
        "root": donor.display().to_string(),
        "cargo_home": donor_home.display().to_string(),
        "rustc": rustc,
        "times": times,
    });
    fs::write(donor.join(MANIFEST), manifest.to_string()).unwrap();
    let out = Command::new("sh")
        .current_dir(donor)
        .args([
            "-c",
            "tar -c -f - engine/target ignite/target cloud-pack.json | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::remove_file(donor.join(MANIFEST)).unwrap();
    let name = name(packed);
    let half = out.stdout.len() / 2;
    let mut index = String::new();
    for (n, part) in [&out.stdout[..half], &out.stdout[half..]]
        .iter()
        .enumerate()
    {
        let part_name = format!("{name}.part-0{n}");
        fs::write(mirror.join(&part_name), part).unwrap();
        writeln!(index, "{part_name} {}", part.len()).unwrap();
    }
    fs::write(mirror.join(format!("{name}.parts")), index).unwrap();
}

#[test]
fn the_unpacked_dependency_files_name_this_checkout_and_cargo_home() {
    let f = Fixture::new("paths", true, RUSTC);
    f.own_build();
    let outcome = f.unpack(None).unwrap();
    let Outcome::Unpacked {
        commit,
        behind,
        dirs,
        ..
    } = outcome
    else {
        panic!("not unpacked: {outcome:?}");
    };
    assert_eq!((commit, behind), (f.packed.clone(), 1));
    assert_eq!(dirs, DIRS.map(str::to_owned).to_vec());
    let data = fs::read(
        f.clone
            .join("engine/target/debug/.fingerprint/kept-0123/dep-lib-kept"),
    )
    .unwrap();
    let kept = format!("{}/src/kept.rs", f.clone.display());
    let registry = format!("{}/registry/src/serde-1.0/lib.rs", f.cargo_home.display());
    assert_eq!(data, dep_info(&[&kept, &registry]));
    assert!(f.clone.join("ignite/target/debug/ignite").is_file());
    assert!(
        !f.clone.join("engine/target/debug/own.txt").exists(),
        "the checkout's target directory is replaced, not merged"
    );
    assert!(!f.clone.join(MANIFEST).exists());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn an_unchanged_file_takes_the_recorded_time_and_a_changed_one_does_not() {
    let f = Fixture::new("files", true, RUSTC);
    write(&f.clone.join("src/edited.rs"), "uncommitted");
    f.unpack(None).unwrap();
    assert_eq!(modified(&f.clone.join("src/kept.rs")), recorded());
    assert_eq!(modified(&f.clone.join("data/cards/a.txt")), recorded());
    for changed in ["src/changed.rs", "data/new/b.txt", "src/edited.rs"] {
        assert!(
            modified(&f.clone.join(changed)) > recorded(),
            "{changed} kept an old time"
        );
    }
}

#[test]
fn a_directory_with_an_added_file_does_not_take_its_time() {
    let f = Fixture::new("dirs", true, RUSTC);
    f.unpack(None).unwrap();
    assert_eq!(modified(&f.clone.join("data/cards")), recorded());
    assert_eq!(modified(&f.clone.join("data")), recorded());
    assert_eq!(modified(&f.clone), recorded());
    assert!(modified(&f.clone.join("data/new")) > recorded());
    // Only an entry added or deleted directly in it changes a directory: `src/changed.rs` was
    // edited in place.
    assert_eq!(modified(&f.clone.join("src")), recorded());
}

#[test]
fn the_lookup_takes_the_nearest_ancestors_pack() {
    let f = Fixture::new("nearest", true, RUSTC);
    // A newer commit with no pack of its own, so the pack is two first-parent commits back.
    write(&f.clone.join("src/third.rs"), "third");
    commit(&f.clone_with_user(), "third");
    let outcome = f.unpack(None).unwrap();
    assert!(
        matches!(&outcome, Outcome::Unpacked { commit, behind: 2, .. } if *commit == f.packed),
        "{outcome:?}"
    );
    // A build at least as new as the pack is kept.
    let outcome = f.unpack(Some(&f.leased)).unwrap();
    assert!(matches!(outcome, Outcome::Skipped(_)), "{outcome:?}");
}

#[test]
fn a_rustc_mismatch_leaves_the_target_folder_untouched() {
    let f = Fixture::new("rustc", true, "rustc 1.98.0 (fedcba987 2026-10-01)");
    let own = f.own_build();
    let outcome = f.unpack(None).unwrap();
    assert!(matches!(outcome, Outcome::Skipped(_)), "{outcome:?}");
    assert_eq!(fs::read_to_string(own).unwrap(), "own");
    assert!(!f.clone.join("ignite/target").exists());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn a_missing_pack_leaves_the_target_folder_untouched() {
    let f = Fixture::new("missing", false, RUSTC);
    let own = f.own_build();
    let before = modified(&f.clone.join("src/kept.rs"));
    let outcome = f.unpack(None).unwrap();
    assert!(matches!(outcome, Outcome::Skipped(_)), "{outcome:?}");
    assert_eq!(fs::read_to_string(own).unwrap(), "own");
    assert_eq!(modified(&f.clone.join("src/kept.rs")), before);
}

impl Fixture {
    /// The clone, with a committer set so a test can commit in it.
    fn clone_with_user(&self) -> PathBuf {
        git(&self.clone, &["config", "user.name", "Test"]);
        git(&self.clone, &["config", "user.email", "test@example.com"]);
        self.clone.clone()
    }
}
