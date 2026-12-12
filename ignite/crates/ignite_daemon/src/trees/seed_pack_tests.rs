//! Each test makes a pack from a small git repository, as the fleet machine would, serves it as
//! a mirror from a temporary directory through a `file://` address, and unpacks it into a clone.

use std::fmt::Write as _;

use super::lookup::name;
use super::*;

const RUSTC: &str = "rustc 1.99.0 (abcdef012 2026-11-01)";
const DIRS: [&str; 2] = ["engine/target", "ignite/target"];

/// `[pool.cloud] repack_paths` as the fixture configures it: `engine/target` is never left out.
const REQUIRED: [&str; 1] = ["engine/crates/**"];

const GB: u64 = 1_000_000_000;

/// The unpacked sizes the fixture's manifest records, larger than its folders really are so a
/// test can fake a disk too small for them.
const SIZES: [(&str, u64); 3] = [
    ("engine/target", 10 * GB),
    ("ignite/target", 20 * GB),
    ("gate", GB),
];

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

fn empty_commit(dir: &Path, message: &str) -> Commit {
    git(dir, &["commit", "--quiet", "--allow-empty", "-m", message]);
    refs::head(dir).unwrap()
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
    donor_cargo_home: PathBuf,
    cargo_home: PathBuf,
    home: PathBuf,
    /// Where the donor built the pack's `outside` folder.
    built_at: PathBuf,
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
            donor_cargo_home: dir.join("donor-cargo-home"),
            cargo_home: dir.join("cargo-home"),
            home: dir.join("home"),
            built_at: dir.join("donor-gate"),
            mirror,
            clone,
            packed,
            leased,
        }
    }

    fn unpack(&self, built: Option<&Commit>) -> Result<Outcome, String> {
        self.unpack_with_free(built, &|_| None)
    }

    /// [`Fixture::unpack`] on a volume whose free space `free` gives.
    fn unpack_with_free(
        &self,
        built: Option<&Commit>,
        free: &dyn Fn(&Path) -> Option<u64>,
    ) -> Result<Outcome, String> {
        let url = format!("file://{}", self.mirror.display());
        let dirs: Vec<String> = DIRS.iter().map(|d| (*d).to_owned()).collect();
        let required: Vec<String> = REQUIRED.iter().map(|d| (*d).to_owned()).collect();
        unpack(&Pack {
            url: &url,
            checkout: &self.clone,
            dirs: &dirs,
            rustc: RUSTC,
            cargo_home: &self.cargo_home,
            home: &self.home,
            built,
            required: &required,
            free,
            fallback: None,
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
/// [`RECORDED`], and serves the pack from `mirror` in three parts, with the manifest first. The pack also holds `gate/`,
/// a target directory built at `donor-gate` beside the donor and placed at `targets/gate` under
/// the home directory, with a build script's output naming that path and an owner stamp naming
/// the donor.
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
    let built_at = dir.join("donor-gate");
    let gate = donor.join("gate");
    let gate_fingerprint = gate.join("release/.fingerprint/kept-4567");
    fs::create_dir_all(&gate_fingerprint).unwrap();
    fs::write(gate_fingerprint.join("dep-lib-kept"), dep_info(&[&kept])).unwrap();
    write(
        &gate.join("release/build/kept-89ab/root-output"),
        &format!("{}/release/build/kept-89ab/out", built_at.display()),
    );
    write(&gate.join(".owner"), &format!("{}\n", donor.display()));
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
        "outside": [{
            "dir": "gate",
            "home": "targets/gate",
            "built_at": built_at.display().to_string(),
            "stamps": [".owner"],
        }],
        "sizes": SIZES,
    });
    fs::write(donor.join(MANIFEST), manifest.to_string()).unwrap();
    let out = Command::new("sh")
        // The pack reader expects the manifest before any AppleDouble or PAX headers.
        .env("COPYFILE_DISABLE", "1")
        .current_dir(donor)
        .args([
            "-c",
            "tar --format ustar -c -f - cloud-pack.json engine/target ignite/target gate | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::remove_file(donor.join(MANIFEST)).unwrap();
    fs::remove_dir_all(&gate).unwrap();
    let name = name(packed);
    let third = out.stdout.len() / 3;
    let mut index = String::new();
    for (n, part) in out.stdout.chunks(third.max(1)).enumerate() {
        let part_name = format!("{name}.part-0{n}");
        fs::write(mirror.join(&part_name), part).unwrap();
        writeln!(index, "{part_name} {}", part.len()).unwrap();
    }
    fs::write(mirror.join(format!("{name}.parts")), index).unwrap();
}

#[test]
fn unpacking_aliases_the_packs_cargo_home_and_rewrites_the_checkout() {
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
    #[cfg(unix)]
    {
        assert_eq!(pack_cargo_home(&f.clone), Some(f.donor_cargo_home.clone()));
        assert_eq!(
            fs::read_link(&f.donor_cargo_home).unwrap(),
            ignite_os::paths::canonicalize(&f.cargo_home).unwrap()
        );
        let registry = format!(
            "{}/registry/src/serde-1.0/lib.rs",
            f.donor_cargo_home.display()
        );
        assert_eq!(data, dep_info(&[&kept, &registry]));
    }
    #[cfg(not(unix))]
    {
        assert_eq!(pack_cargo_home(&f.clone), None);
        let registry = format!("{}/registry/src/serde-1.0/lib.rs", f.cargo_home.display());
        assert_eq!(data, dep_info(&[&kept, &registry]));
    }
    assert!(f.clone.join("ignite/target/debug/ignite").is_file());
    assert!(
        !f.clone.join("engine/target/debug/own.txt").exists(),
        "the checkout's target directory is replaced, not merged"
    );
    assert!(!f.clone.join(MANIFEST).exists());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn unpacking_falls_back_to_rewriting_cargo_home_when_the_packs_path_is_a_real_directory() {
    let f = Fixture::new("cargo-home-fallback", true, RUSTC);
    fs::create_dir_all(&f.donor_cargo_home).unwrap();
    let outcome = f.unpack(None).unwrap();
    assert!(matches!(outcome, Outcome::Unpacked { .. }), "{outcome:?}");
    assert_eq!(pack_cargo_home(&f.clone), None);
    assert!(
        !fs::symlink_metadata(&f.donor_cargo_home)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let data = fs::read(
        f.clone
            .join("engine/target/debug/.fingerprint/kept-0123/dep-lib-kept"),
    )
    .unwrap();
    let kept = format!("{}/src/kept.rs", f.clone.display());
    let registry = format!("{}/registry/src/serde-1.0/lib.rs", f.cargo_home.display());
    assert_eq!(data, dep_info(&[&kept, &registry]));
}

#[test]
fn an_outside_folder_replaces_the_one_under_home_and_names_this_checkout() {
    let f = Fixture::new("outside", true, RUSTC);
    let gate = f.home.join("targets/gate");
    write(&gate.join("release/stale.txt"), "stale");
    let outcome = f.unpack(None).unwrap();
    let Outcome::Unpacked { outside, .. } = outcome else {
        panic!("not unpacked: {outcome:?}");
    };
    assert_eq!(outside, vec![gate.clone()]);
    assert!(!gate.join("release/stale.txt").exists());
    let checkout = ignite_os::paths::canonicalize(&f.clone).unwrap();
    assert_eq!(
        fs::read_to_string(gate.join(".owner")).unwrap(),
        format!("{}\n", checkout.display())
    );
    let data = fs::read(gate.join("release/.fingerprint/kept-4567/dep-lib-kept")).unwrap();
    let kept = format!("{}/src/kept.rs", f.clone.display());
    assert_eq!(data, dep_info(&[&kept]));
    assert_eq!(
        fs::read_to_string(gate.join("release/build/kept-89ab/root-output")).unwrap(),
        format!("{}/release/build/kept-89ab/out", gate.display())
    );
    assert!(!f.built_at.exists());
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

#[test]
fn parts_stream_into_the_extraction_without_a_joined_file() {
    let f = Fixture::new("stream", true, RUSTC);
    let staged = std::cell::RefCell::new(Vec::new());
    // Free space is asked for once the manifest is read and the parts are still being fed.
    let outcome = f
        .unpack_with_free(None, &|staging| {
            for entry in fs::read_dir(staging).unwrap() {
                staged
                    .borrow_mut()
                    .push(entry.unwrap().file_name().to_string_lossy().into_owned());
            }
            None
        })
        .unwrap();
    let Outcome::Unpacked {
        dirs, shortfall, ..
    } = outcome
    else {
        panic!("not unpacked: {outcome:?}");
    };
    assert_eq!(dirs, DIRS.map(str::to_owned).to_vec());
    assert_eq!(shortfall, None);
    let staged = staged.into_inner();
    assert!(
        staged.iter().all(|name| name.contains(".part-")),
        "the staging folder held more than parts: {staged:?}"
    );
    assert!(f.clone.join("ignite/target/debug/ignite").is_file());
    assert!(f.clone.join("engine/target/debug/libkept.rlib").is_file());
    assert!(f.home.join("targets/gate/.owner").is_file());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn a_short_disk_leaves_out_the_largest_target_but_swaps_in_the_required_one() {
    let f = Fixture::new("short", true, RUSTC);
    f.own_build();
    // The whole pack needs 31 GB plus the 4 GB margin; without `ignite/target`, 15 GB.
    let outcome = f.unpack_with_free(None, &|_| Some(20 * GB)).unwrap();
    let Outcome::Unpacked {
        dirs, shortfall, ..
    } = outcome
    else {
        panic!("not unpacked: {outcome:?}");
    };
    assert_eq!(dirs, vec!["engine/target".to_owned()]);
    let shortfall = shortfall.expect("a shortfall");
    assert_eq!(
        shortfall.to_string(),
        "left out ignite/target (20.0 GB) for lack of space: 20.0 GB free, 35.0 GB needed"
    );
    assert!(f.clone.join("engine/target/debug/libkept.rlib").is_file());
    assert!(!f.clone.join("engine/target/debug/own.txt").exists());
    assert!(!f.clone.join("ignite/target").exists());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn a_disk_too_short_for_the_required_target_is_skipped_with_the_numbers() {
    let f = Fixture::new("too-short", true, RUSTC);
    let own = f.own_build();
    let outcome = f.unpack_with_free(None, &|_| Some(12 * GB)).unwrap();
    let Outcome::Skipped(reason) = outcome else {
        panic!("not skipped: {outcome:?}");
    };
    assert_eq!(
        reason,
        "even without ignite/target, gate, the pack needs 14.0 GB, and the disk has 12.0 GB free \
         (35.0 GB for the whole pack, with a margin of 4.0 GB)"
    );
    assert_eq!(fs::read_to_string(own).unwrap(), "own");
    assert!(!f.clone.join("ignite/target").exists());
    assert!(!staging(&f.clone).exists());
}

#[test]
fn family_gated_outside_folder_is_deferred_until_its_family_runs_and_checked_for_space() {
    let f = Fixture::new("outside-gated", false, RUSTC);
    let donor = f.clone.with_file_name("donor");
    let dir = f.clone.parent().unwrap().to_path_buf();
    // Build a pack whose `outside` folder is gated on family `"bench-counts"`.
    make_pack_with_families(&donor, &dir, &f.mirror, &f.packed, RUSTC, &["bench-counts"]);

    // Initial unpack skips `gate` (2.0 GB not extracted, not counted against free disk) and
    // records it as deferred beside the checkout.
    let outcome = f.unpack(None).unwrap();
    let Outcome::Unpacked { outside, .. } = outcome else {
        panic!("not unpacked: {outcome:?}");
    };
    assert!(
        outside.is_empty(),
        "gated outside folder should be deferred"
    );
    assert!(!f.home.join("targets/gate").exists());
    let deferred = super::outside::load_deferred(&f.clone).expect("deferred metadata");
    assert_eq!(deferred.entries.len(), 1);
    assert_eq!(deferred.entries[0].dir, "gate");
    assert_eq!(deferred.entries[0].families, vec!["bench-counts"]);

    let url = format!("file://{}", f.mirror.display());
    let dirs: Vec<String> = DIRS.iter().map(|d| (*d).to_owned()).collect();
    let make_pack_req = |free: &'static dyn Fn(&Path) -> Option<u64>| Pack {
        url: &url,
        checkout: &f.clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &f.cargo_home,
        home: &f.home,
        built: None,
        required: &[],
        free,
        fallback: None,
    };

    // If free space is too small for `gate` (1 GB + 4 GB margin), skip cleanly without filling
    // the disk, and keep the entry deferred.
    let short = super::outside::unpack_outside(
        &make_pack_req(&|_| Some(2 * GB)),
        &f.packed,
        "bench-counts",
        &fetch,
    )
    .unwrap();
    assert!(matches!(short, Outcome::Skipped(_)), "{short:?}");
    assert!(!f.home.join("targets/gate").exists());

    // With enough room, extracting for `"bench-counts"` places `targets/gate` and clears the
    // deferred file.
    let placed = super::outside::unpack_outside(
        &make_pack_req(&|_| Some(10 * GB)),
        &f.packed,
        "bench-counts",
        &fetch,
    )
    .unwrap();
    let Outcome::Unpacked { outside, dirs, .. } = placed else {
        panic!("expected outside unpack: {placed:?}");
    };
    assert!(dirs.is_empty());
    assert_eq!(outside, vec![f.home.join("targets/gate")]);
    assert!(f.home.join("targets/gate/.owner").is_file());
    assert!(super::outside::load_deferred(&f.clone).is_none());
}
#[test]
fn an_evicted_outside_folder_can_be_restored_from_a_pack_without_family_tags() {
    let f = Fixture::new("outside-evicted", false, RUSTC);
    let donor = f.clone.with_file_name("donor");
    let dir = f.clone.parent().unwrap();
    make_pack_with_families(&donor, dir, &f.mirror, &f.packed, RUSTC, &[]);
    assert!(matches!(f.unpack(None).unwrap(), Outcome::Unpacked { .. }));
    let output = f.home.join("targets/gate");
    assert!(output.is_dir());
    let entry = super::outside::DeferredEntry {
        dir: "gate".to_owned(),
        families: vec!["bench-counts".to_owned()],
    };
    super::outside::defer_again(&f.clone, &f.packed, entry).unwrap();
    fs::remove_dir_all(&output).unwrap();
    let url = format!("file://{}", f.mirror.display());
    let outcome = super::outside::unpack_outside(
        &Pack {
            url: &url,
            checkout: &f.clone,
            dirs: &DIRS.map(str::to_owned),
            rustc: RUSTC,
            cargo_home: &f.cargo_home,
            home: &f.home,
            built: None,
            required: &[],
            free: &|_| Some(10 * GB),
            fallback: None,
        },
        &f.packed,
        "bench-counts",
        &fetch,
    )
    .unwrap();
    assert!(matches!(outcome, Outcome::Unpacked { outside, .. } if outside == [output.clone()]));
    assert!(output.join(".owner").is_file());
    assert!(super::outside::load_deferred(&f.clone).is_none());
}

#[test]
fn a_short_disk_leaves_out_client_target_and_outside_folder_for_fresh_checkout() {
    let f = Fixture::new("fresh-client", false, RUSTC);
    let donor = f.clone.with_file_name("donor");
    let dir = f.clone.parent().unwrap().to_path_buf();
    make_pack_with_client(&donor, &dir, &f.mirror, &f.packed, RUSTC);

    // Fresh checkout: neither `client/target` nor `engine/target` exists yet.
    assert!(!f.clone.join("client/target").exists());
    assert!(!f.clone.join("engine/target").exists());

    // Pack holds `engine/target` (10 GB), `client/target` (20 GB), and active top-level `outside`
    // folder `gate` (4 GB) — 38 GB with the 4 GB margin. Even when `pack.dirs` omits
    // `client/target`, both `client/target` and `gate` are dropped so `engine/target` fits in
    // 15 GB free.
    let url = format!("file://{}", f.mirror.display());
    let dirs = vec!["engine/target".to_owned()];
    let required: Vec<String> = REQUIRED.iter().map(|d| (*d).to_owned()).collect();
    let outcome = unpack(&Pack {
        url: &url,
        checkout: &f.clone,
        dirs: &dirs,
        rustc: RUSTC,
        cargo_home: &f.cargo_home,
        home: &f.home,
        built: None,
        required: &required,
        free: &|_| Some(15 * GB),
        fallback: None,
    })
    .unwrap();
    let Outcome::Unpacked {
        dirs,
        outside,
        shortfall,
        ..
    } = outcome
    else {
        panic!("not unpacked: {outcome:?}");
    };
    assert_eq!(dirs, vec!["engine/target".to_owned()]);
    assert!(outside.is_empty());
    let shortfall = shortfall.expect("a shortfall");
    assert_eq!(
        shortfall.to_string(),
        "left out client/target (20.0 GB), gate (4.0 GB) for lack of space: 15.0 GB free, 38.0 GB needed"
    );
    assert!(f.clone.join("engine/target/debug/libkept.rlib").is_file());
    assert!(!f.clone.join("client/target").exists());
    assert!(!f.home.join("targets/gate").exists());
}

fn make_pack_with_client(donor: &Path, dir: &Path, mirror: &Path, packed: &Commit, rustc: &str) {
    let donor_home = dir.join("donor-cargo-home");
    let fingerprint = donor.join("engine/target/debug/.fingerprint/kept-0123");
    fs::create_dir_all(&fingerprint).unwrap();
    let kept = format!("{}/src/kept.rs", donor.display());
    fs::write(fingerprint.join("dep-lib-kept"), dep_info(&[&kept])).unwrap();
    write(&donor.join("engine/target/debug/libkept.rlib"), "lib");
    write(&donor.join("client/target/debug/client"), "binary");
    let built_at = dir.join("donor-gate");
    let gate = donor.join("gate");
    write(&gate.join(".owner"), &format!("{}\n", donor.display()));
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
        "outside": [{
            "dir": "gate",
            "home": "targets/gate",
            "built_at": built_at.display().to_string(),
            "stamps": [".owner"],
        }],
        "sizes": [
            ["engine/target", 10 * GB],
            ["client/target", 20 * GB],
            ["gate", 4 * GB],
        ],
    });
    fs::write(donor.join(MANIFEST), manifest.to_string()).unwrap();
    let out = Command::new("sh")
        .env("COPYFILE_DISABLE", "1")
        .current_dir(donor)
        .args([
            "-c",
            "tar --format ustar -c -f - cloud-pack.json engine/target client/target gate | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::remove_file(donor.join(MANIFEST)).unwrap();
    fs::remove_dir_all(&gate).unwrap();
    let name = name(packed);
    let part_name = format!("{name}.part-00");
    fs::write(mirror.join(&part_name), &out.stdout).unwrap();
    fs::write(
        mirror.join(format!("{name}.parts")),
        format!("{part_name} {}\n", out.stdout.len()),
    )
    .unwrap();
}

#[path = "seed_pack_fallback_tests.rs"]
mod fallback_tests;

fn make_pack_with_families(
    donor: &Path,
    dir: &Path,
    mirror: &Path,
    packed: &Commit,
    rustc: &str,
    families: &[&str],
) {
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
    let built_at = dir.join("donor-gate");
    let gate = donor.join("gate");
    let gate_fingerprint = gate.join("release/.fingerprint/kept-4567");
    fs::create_dir_all(&gate_fingerprint).unwrap();
    fs::write(gate_fingerprint.join("dep-lib-kept"), dep_info(&[&kept])).unwrap();
    write(
        &gate.join("release/build/kept-89ab/root-output"),
        &format!("{}/release/build/kept-89ab/out", built_at.display()),
    );
    write(&gate.join(".owner"), &format!("{}\n", donor.display()));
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
        "outside": [{
            "dir": "gate",
            "home": "targets/gate",
            "built_at": built_at.display().to_string(),
            "stamps": [".owner"],
            "families": families,
        }],
        "sizes": SIZES,
    });
    fs::write(donor.join(MANIFEST), manifest.to_string()).unwrap();
    let out = Command::new("sh")
        .env("COPYFILE_DISABLE", "1")
        .current_dir(donor)
        .args([
            "-c",
            "tar --format ustar -c -f - cloud-pack.json engine/target ignite/target gate | zstd -3 -q -c",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::remove_file(donor.join(MANIFEST)).unwrap();
    fs::remove_dir_all(&gate).unwrap();
    let name = name(packed);
    let third = out.stdout.len() / 3;
    let mut index = String::new();
    for (n, part) in out.stdout.chunks(third.max(1)).enumerate() {
        let part_name = format!("{name}.part-0{n}");
        fs::write(mirror.join(&part_name), part).unwrap();
        writeln!(index, "{part_name} {}", part.len()).unwrap();
    }
    fs::write(mirror.join(format!("{name}.parts")), index).unwrap();
}

#[path = "seed_pack_root_tests.rs"]
mod root;
