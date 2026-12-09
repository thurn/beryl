//! The sweep of replaced builds over Cargo profile directories written by hand: fingerprint
//! folders whose JSON records each unit's settings and its dependencies' fingerprints.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};
use std::{fs, io};

use super::{CleanupMode, Size, sweep_superseded, sweep_unused};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A target directory under the system temp directory, deleted when dropped.
struct Target(PathBuf);

impl Target {
    fn new() -> Target {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-sweep-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("debug/.fingerprint")).unwrap();
        Target(dir)
    }

    fn profile(&self) -> PathBuf {
        self.0.join("debug")
    }

    /// Writes unit `name` (`<crate>-<hash>`) as [`Target::unit_at`] does, written at 1000 s.
    fn unit(&self, name: &str, kind: &str, fingerprint: u64, settings: &str, deps: &[(&str, u64)]) {
        self.unit_at(name, kind, fingerprint, settings, deps, 1000);
    }

    /// Writes unit `name` (`<crate>-<hash>`) with fingerprint file `kind`, fingerprint
    /// `fingerprint`, the JSON `settings` and `deps` as `(name, fingerprint)`, and a library in
    /// `deps/`, all last written `age` seconds after the epoch.
    fn unit_at(
        &self,
        name: &str,
        kind: &str,
        fingerprint: u64,
        settings: &str,
        deps: &[(&str, u64)],
        age: u64,
    ) {
        let folder = self.profile().join(".fingerprint").join(name);
        fs::create_dir_all(&folder).unwrap();
        let deps: Vec<String> = deps
            .iter()
            .map(|(dep, f)| format!("[1,\"{dep}\",false,{f}]"))
            .collect();
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(age);
        let files = [
            (
                folder.join(kind),
                format!("{:016x}", fingerprint.swap_bytes()),
            ),
            (
                folder.join(format!("{kind}.json")),
                format!("{{{settings}\"deps\":[{}]}}", deps.join(",")),
            ),
            (
                self.profile().join("deps").join(format!("lib{name}.rlib")),
                String::new(),
            ),
        ];
        for (path, text) in files {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        }
    }

    fn sweep(&self) -> Vec<String> {
        sweep_superseded(&self.0, &BTreeSet::new())
            .iter()
            .map(|folder| name_of(folder))
            .collect()
    }

    fn has(&self, name: &str) -> bool {
        self.profile().join(".fingerprint").join(name).exists()
    }
}

#[test]
fn a_partial_trace_only_removes_unreferenced_variants_of_the_targets_it_used() {
    let target = Target::new();
    let settings = r#""path":123,"target":456,"compile_kind":0,"features":"default","#;
    for (name, kind, fingerprint, settings) in [
        ("pkg-aaaa", "lib-pkg", 11, settings),
        ("pkg-bbbb", "lib-pkg", 12, settings),
        ("pkg-cccc", "lib-pkg", 13, settings),
        ("pkg-dddd", "test-lib-pkg", 14, settings),
        (
            "pkg-eeee",
            "lib-pkg",
            15,
            r#""path":789,"target":456,"compile_kind":0,"#,
        ),
    ] {
        target.unit(name, kind, fingerprint, settings, &[]);
    }
    target.unit("app-aaaa", "bin-app", 21, settings, &[("pkg", 13)]);
    let trace = BTreeSet::from([ignite_os::paths::canonicalize(
        target.profile().join(".fingerprint/pkg-bbbb"),
    )
    .unwrap()]);
    sweep_unused(&target.0, &trace, &mut || Ok::<_, io::Error>(())).unwrap();

    assert!(!target.has("pkg-aaaa"));
    assert!(!target.profile().join("deps/libpkg-aaaa.rlib").exists());
    for name in ["pkg-bbbb", "pkg-cccc", "pkg-dddd", "pkg-eeee", "app-aaaa"] {
        assert!(target.has(name), "{name} was still in use");
        assert!(
            target
                .profile()
                .join(format!("deps/lib{name}.rlib"))
                .exists()
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_cloned_output_stays_under_the_ceiling_while_its_donor_holds_the_blocks() {
    use ignite_os::clones::Clones as _;

    let target = Target::new();
    if !ignite_os::Native.copies_are_clones(&target.0) {
        return;
    }
    let donor = target.0.join("donor");
    let copy = target.0.join("copy");
    fs::create_dir(&donor).unwrap();
    let ceiling = 64 * 1024;
    let library = "libpkg.rlib";
    fs::write(donor.join(library), vec![b'x'; 256 * 1024]).unwrap();
    ignite_os::Native.clone_tree(&donor, &copy).unwrap();

    let dirs = std::slice::from_ref(&copy);
    assert!(Size::Logical.measure(dirs).unwrap() > ceiling);
    super::clean(
        dirs,
        ceiling,
        &BTreeSet::new(),
        Size::Private,
        CleanupMode::Routine,
        || -> io::Result<()> { panic!("shared blocks invalidated recorded builds") },
        |stage, _| panic!("shared blocks triggered {stage}"),
    )
    .unwrap();
    assert!(copy.join(library).is_file());

    fs::remove_dir_all(donor).unwrap();
    assert!(Size::Private.measure(dirs).unwrap() > ceiling);
}

impl Drop for Target {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn name_of(folder: &Path) -> String {
    folder.file_name().unwrap().to_string_lossy().into_owned()
}

const DEV: &str = r#""profile":1,"features":"[]","#;
const TEST: &str = r#""profile":2,"features":"[]","#;
/// What Cargo records for a unit that runs a build script.
const RUN: &str = r#""profile":0,"features":"","target":0,"#;

#[test]
fn build_script_runs_of_two_profiles_are_both_kept() {
    let t = Target::new();
    // Each profile builds the library against its own run of the build script, and Cargo
    // records both runs with the same zeroed settings.
    t.unit(
        "pm-aaaa",
        "run-build-script-build-script-build",
        11,
        RUN,
        &[("build_script_build", 1)],
    );
    t.unit(
        "pm-bbbb",
        "run-build-script-build-script-build",
        12,
        RUN,
        &[("build_script_build", 2)],
    );
    t.unit("pm-cccc", "build-script-build-script-build", 1, DEV, &[]);
    t.unit("pm-dddd", "build-script-build-script-build", 2, TEST, &[]);
    t.unit_at(
        "pm-eeee",
        "lib-pm",
        21,
        DEV,
        &[("build_script_build", 11)],
        900,
    );
    t.unit_at(
        "pm-ffff",
        "lib-pm",
        22,
        TEST,
        &[("build_script_build", 12)],
        1100,
    );
    assert_eq!(t.sweep(), Vec::<String>::new());
}

#[test]
fn a_library_two_live_builds_use_with_other_dependencies_is_kept() {
    let t = Target::new();
    // Two programs of different crates, each against its own build of `shared`, whose
    // settings are the same and whose dependencies differ.
    t.unit("dep-aaaa", "lib-dep", 1, DEV, &[]);
    t.unit(
        "dep-bbbb",
        "lib-dep",
        2,
        r#""profile":1,"features":"[\"x\"]","#,
        &[],
    );
    t.unit_at("shared-aaaa", "lib-shared", 11, DEV, &[("dep", 1)], 900);
    t.unit_at("shared-bbbb", "lib-shared", 12, DEV, &[("dep", 2)], 1100);
    t.unit("one-aaaa", "bin-one", 21, DEV, &[("shared", 11)]);
    t.unit("two-aaaa", "bin-two", 22, DEV, &[("shared", 12)]);
    assert_eq!(t.sweep(), Vec::<String>::new());
}

#[test]
fn a_replaced_program_goes_with_the_dependencies_only_it_used() {
    let t = Target::new();
    t.unit("dep-aaaa", "lib-dep", 1, DEV, &[]);
    t.unit_at("core-aaaa", "lib-core", 11, DEV, &[("dep", 1)], 500);
    t.unit_at("core-bbbb", "lib-core", 12, DEV, &[("dep", 1)], 1500);
    t.unit_at("app-aaaa", "bin-app", 21, DEV, &[("core", 11)], 600);
    t.unit_at("app-bbbb", "bin-app", 22, DEV, &[("core", 12)], 1600);
    assert_eq!(t.sweep(), ["app-aaaa", "core-aaaa"]);
    assert!(!t.profile().join("deps/libcore-aaaa.rlib").exists());
    assert!(!t.has("core-aaaa") && !t.has("app-aaaa"));
    assert!(t.has("dep-aaaa") && t.has("core-bbbb") && t.has("app-bbbb"));
}

#[test]
fn every_build_of_a_dependency_rebuilt_in_place_is_kept() {
    let t = Target::new();
    // `app` recorded a fingerprint of `core` that no unit has any more: `core` was rebuilt in
    // its own folder since. Which build `app` will use is unknown, so both are kept.
    t.unit_at("core-aaaa", "lib-core", 13, DEV, &[], 500);
    t.unit_at("core-bbbb", "lib-core", 14, DEV, &[], 1500);
    t.unit("app-aaaa", "bin-app", 21, DEV, &[("core", 12)]);
    assert_eq!(t.sweep(), Vec::<String>::new());
}

#[test]
fn a_fingerprint_folder_that_cannot_be_deleted_keeps_its_outputs() {
    let t = Target::new();
    t.unit_at("app-aaaa", "bin-app", 21, DEV, &[], 600);
    t.unit_at("app-bbbb", "bin-app", 22, DEV, &[], 1600);
    // A folder inside the replaced unit's fingerprint folder that nothing can be deleted from
    // stands for a sweep that stops partway through that folder.
    let stuck = t.profile().join(".fingerprint/app-aaaa/stuck");
    fs::create_dir(&stuck).unwrap();
    fs::write(stuck.join("file"), "").unwrap();
    let blocked = crate::test_process::block_deletion(&stuck.join("file"));
    let swept = t.sweep();
    drop(blocked);
    // Cargo reads a surviving fingerprint, so the files it names must survive with it.
    assert_eq!(swept, Vec::<String>::new());
    assert!(t.profile().join("deps/libapp-aaaa.rlib").exists());
}

#[test]
fn ceiling_cleanup_stops_after_the_first_stage_that_makes_room() {
    let write_bytes = |file: &Path, count| {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, vec![b'x'; count]).unwrap();
    };
    for (ceiling, expected) in [
        (870, vec!["replaced objects and builds"]),
        (
            780,
            vec!["replaced objects and builds", "incremental caches"],
        ),
        (
            530,
            vec![
                "replaced objects and builds",
                "incremental caches",
                "stale Cargo fingerprint variants",
            ],
        ),
        (
            420,
            vec![
                "replaced objects and builds",
                "incremental caches",
                "stale Cargo fingerprint variants",
                "remaining profiles",
            ],
        ),
        // The 130-byte file outside any profile is still over the 120-byte target.
        (
            150,
            vec![
                "replaced objects and builds",
                "incremental caches",
                "stale Cargo fingerprint variants",
                "remaining profiles",
                "build directories",
            ],
        ),
    ] {
        let target = Target::new();
        let profile = target.profile();
        // Different features keep these both in the replaced-unit pass. The previous build
        // used only the second, as shown by its Cargo fingerprint trace.
        let current = profile.join(".fingerprint/pkg-bbbb/lib-pkg");
        let unused = profile.join(".fingerprint/pkg-aaaa/lib-pkg");
        for (fingerprint, unit, age) in [(&current, "bbbb", 2), (&unused, "aaaa", 1)] {
            write_bytes(fingerprint, 10);
            write_bytes(&profile.join(format!("deps/libpkg-{unit}.rlib")), 100);
            let object = profile.join(format!("deps/pkg-bbbb.cgu.abc{age}.rcgu.o"));
            write_bytes(&object, if age == 1 { 240 } else { 120 });
            fs::File::options()
                .write(true)
                .open(&object)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(age))
                .unwrap();
        }
        // Keep the units distinct in the replaced-unit pass.
        for (fingerprint, features) in [(&current, "default"), (&unused, "legacy")] {
            fs::write(
                fingerprint.with_extension("json"),
                format!(
                    "{{\"path\":1,\"target\":2,\"compile_kind\":0,\"features\":\"{features}\"}}"
                ),
            )
            .unwrap();
        }
        write_bytes(&profile.join("incremental/cache"), 100);
        write_bytes(&target.0.join("other-output"), 130);
        let build = measure_traced_build(&target, &current);
        assert!(build.bytes.unwrap() > ceiling);
        let mut stages = Vec::new();
        let mut invalidations = 0;
        super::clean(
            std::slice::from_ref(&target.0),
            ceiling,
            &build.fingerprints,
            Size::Logical,
            CleanupMode::DiskPressure,
            || -> io::Result<()> {
                assert!(unused.is_file());
                invalidations += 1;
                Ok(())
            },
            |stage, _| {
                stages.push(stage.to_owned());
            },
        )
        .unwrap();
        assert_eq!(stages, expected);
        assert_eq!(invalidations, usize::from(stages.len() >= 3));
        assert_eq!(current.is_file(), stages.len() < 4);
        assert_eq!(unused.is_file(), stages.len() < 3);
        assert_eq!(profile.join("incremental/cache").exists(), stages.len() < 2);
        assert_eq!(target.0.join("other-output").exists(), stages.len() < 5);
        assert_eq!(target.0.exists(), stages.len() < 5);
    }
}

fn measure_traced_build(target: &Target, fingerprint: &Path) -> super::Measurement {
    let log = target.0.with_extension("log");
    let fingerprint = ignite_os::paths::canonicalize(fingerprint).unwrap();
    fs::write(
        &log,
        format!(
            "DEBUG cargo::core::compiler::fingerprint: fingerprint at: {}\n",
            fingerprint.display()
        ),
    )
    .unwrap();
    let build = super::Measurement::read(std::slice::from_ref(&target.0), Some(&log));
    fs::remove_file(log).unwrap();
    build
}

#[test]
fn routine_cleanup_keeps_recent_incremental_caches_that_disk_pressure_reclaims() {
    for (mode, freed, keeps_middle) in [
        (CleanupMode::Routine, 100, true),
        (CleanupMode::DiskPressure, 200, false),
    ] {
        let target = Target::new();
        let incremental = target.profile().join("incremental");
        // Three crates' caches of 100 bytes, compiled at times 1, 2 and 3.
        for (name, age) in [("old-aaaa", 1), ("middle-bbbb", 2), ("new-cccc", 3)] {
            let session = incremental.join(name).join("s-session");
            fs::create_dir_all(&session).unwrap();
            fs::write(session.join("query-cache.bin"), vec![b'x'; 100]).unwrap();
            for dir in [session, incremental.join(name)] {
                set_dir_modified(&dir, age);
            }
        }
        // Routine cleanup needs fewer than 250 bytes. Disk pressure needs fewer than 200.
        let dirs = std::slice::from_ref(&target.0);
        let mut stages = Vec::new();
        super::clean(
            dirs,
            250,
            &BTreeSet::new(),
            Size::Logical,
            mode,
            || -> io::Result<()> {
                panic!("trimming incremental caches invalidated recorded builds")
            },
            |stage, bytes| stages.push((stage, bytes)),
        )
        .unwrap();
        assert_eq!(stages, [("incremental caches", freed)]);
        assert_eq!(Size::Logical.measure(dirs).unwrap(), 300 - freed);
        assert!(!incremental.join("old-aaaa").exists());
        assert_eq!(incremental.join("middle-bbbb").exists(), keeps_middle);
        assert!(incremental.join("new-cccc").exists());
    }
}

#[test]
fn ceiling_cleanup_deletes_the_profile_built_longest_ago_and_keeps_the_rest() {
    let target = Target::new();
    // Three profiles built at times 1, 2 and 3. The active one also has a small incremental
    // cache, which goes first and does not make enough room.
    // iOS simulator profile sits under its target triple, as Cargo writes a cross build.
    let profiles = [
        ("aarch64-apple-ios-sim/debug", 1),
        ("release", 2),
        ("debug", 3),
    ];
    for (profile, age) in profiles {
        let dir = target.0.join(profile);
        fs::create_dir_all(dir.join(".fingerprint")).unwrap();
        fs::create_dir_all(dir.join("deps")).unwrap();
        fs::write(dir.join("deps/libpkg.rlib"), vec![b'x'; 100]).unwrap();
        for path in [dir.join(".fingerprint"), dir.join("deps"), dir.clone()] {
            set_dir_modified(&path, age);
        }
    }
    let cache = target.profile().join("incremental/app-aaaa");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("query-cache.bin"), vec![b'x'; 10]).unwrap();
    for path in [target.profile().join("incremental"), target.profile()] {
        set_dir_modified(&path, 3);
    }
    // 310 bytes against a ceiling of 300 and a target of 240: the cache's 10 bytes are not
    // enough, so one profile must go as well.
    let mut stages = Vec::new();
    let oldest = target.0.join("aarch64-apple-ios-sim/debug");
    let mut invalidations = 0;
    super::clean(
        std::slice::from_ref(&target.0),
        300,
        &BTreeSet::new(),
        Size::Logical,
        CleanupMode::DiskPressure,
        || -> io::Result<()> {
            assert!(oldest.is_dir());
            invalidations += 1;
            Ok(())
        },
        |stage, bytes| stages.push((stage, bytes)),
    )
    .unwrap();
    assert_eq!(
        stages,
        [
            ("incremental caches", 10),
            ("least recently built profiles", 100)
        ]
    );
    assert_eq!(invalidations, 1);
    assert!(!oldest.exists());
    assert!(target.0.join("release/deps/libpkg.rlib").is_file());
    assert!(target.0.join("debug/deps/libpkg.rlib").is_file());
    assert!(!cache.exists());
}

/// Sets a directory's modification time to `age` seconds after the epoch. Windows opens a
/// directory only with `FILE_FLAG_BACKUP_SEMANTICS`, and sets times only through a handle that
/// may write, so `File::open` failed there with "Access is denied".
fn set_dir_modified(dir: &Path, age: u64) {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(dir)
            .unwrap()
    };
    #[cfg(not(windows))]
    let file = fs::File::open(dir).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(age))
        .unwrap();
}

const REMOVED: &str = "outputs of crates no workspace contains";

/// Fills a checkout in `t` with a `.git` folder, `locks` as `(path, contents)` and a target
/// directory whose `debug` profile holds three live packages and one removed one, `gone`, every
/// file 10 bytes. Returns the target directory and the paths of the removed crate's outputs.
fn checkout_with_removed_crate(t: &Target, locks: &[(&str, &str)]) -> (PathBuf, Vec<PathBuf>) {
    let root = &t.0;
    fs::create_dir_all(root.join(".git")).unwrap();
    for (path, text) in locks {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let target = root.join("target");
    let profile = target.join("debug");
    let write = |path: &str| {
        let path = profile.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, [b'x'; 10]).unwrap();
        path
    };
    // `app` has an integration test, whose files are named after the test, not the package.
    for path in [
        ".fingerprint/app-aaaa/lib-app",
        ".fingerprint/app-bbbb/test-integration-test-sweep",
        ".fingerprint/serde-json-cccc/lib-serde_json",
        ".fingerprint/helper-dddd/lib-helper",
        "deps/libapp-aaaa.rlib",
        "deps/app-aaaa.d",
        "deps/sweep-bbbb",
        "deps/libserde_json-cccc.rlib",
        "deps/libhelper-dddd.rlib",
        "incremental/app-1111/s-session/query-cache.bin",
        "incremental/sweep-2222/s-session/query-cache.bin",
    ] {
        write(path);
    }
    // A target directory holds a lock file of its own that must not count as a workspace.
    fs::write(target.join("CACHEDIR.TAG"), [b'x'; 10]).unwrap();
    fs::write(target.join("Cargo.lock"), "[[package]]\nname = \"gone\"\n").unwrap();
    let removed = [
        ".fingerprint/gone-eeee/lib-gone_cli",
        "deps/libgone-eeee.rlib",
        "deps/gone_cli-eeee",
        "deps/gone-eeee.d",
        "build/gone-ffff/output",
        "incremental/gone_cli-3333/s-session/query-cache.bin",
    ]
    .map(write);
    (target, removed.to_vec())
}

const WORKSPACE_LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n\n\
                              [[package]]\nname = \"serde-json\"\nversion = \"1.0.0\"\n";
const OTHER_LOCK: &str = "[[package]]\nname = \"helper\"\n";

#[test]
fn a_crate_no_lock_file_lists_loses_its_outputs_before_any_incremental_cache() {
    let t = Target::new();
    let (target, removed) = checkout_with_removed_crate(
        &t,
        &[
            ("Cargo.lock", WORKSPACE_LOCK),
            ("tools/Cargo.lock", OTHER_LOCK),
        ],
    );
    let dirs = std::slice::from_ref(&target);
    let total = Size::Logical.measure(dirs).unwrap();
    let mut stages = Vec::new();
    // The removed crate's 60 bytes are enough to get under the ceiling.
    super::clean(
        dirs,
        total - 60 + 1,
        &BTreeSet::new(),
        Size::Logical,
        CleanupMode::Routine,
        || -> io::Result<()> { panic!("removed crates' outputs invalidated recorded builds") },
        |stage, bytes| stages.push((stage, bytes)),
    )
    .unwrap();
    assert_eq!(stages, [(REMOVED, 60)]);
    for path in removed {
        assert!(!path.exists(), "{} was kept", path.display());
    }
    assert!(!target.join("debug/.fingerprint/gone-eeee").exists());
    for path in [
        "deps/libapp-aaaa.rlib",
        "deps/sweep-bbbb",
        "deps/libserde_json-cccc.rlib",
        "deps/libhelper-dddd.rlib",
        "incremental/app-1111",
        "incremental/sweep-2222",
        ".fingerprint/app-bbbb/test-integration-test-sweep",
    ] {
        assert!(
            target.join("debug").join(path).exists(),
            "{path} was deleted"
        );
    }
}

#[test]
fn without_every_lock_file_no_output_counts_as_removed() {
    // No lock file at all, and a second lock file that cannot be read.
    for locks in [
        &[][..],
        &[
            ("Cargo.lock", WORKSPACE_LOCK),
            ("tools/Cargo.lock/x", OTHER_LOCK),
        ][..],
    ] {
        let t = Target::new();
        let (target, removed) = checkout_with_removed_crate(&t, locks);
        let deleted = super::removed::sweep_removed(std::slice::from_ref(&target)).unwrap();
        assert!(!deleted);
        for path in removed {
            assert!(path.exists(), "{} was deleted", path.display());
        }
    }
}
