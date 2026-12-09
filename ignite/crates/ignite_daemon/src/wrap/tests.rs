//! What the wrapper reads from compiler arguments, and what a shim directory holds.
//! A real build through the wrapper is tested in `ignite_cli`'s `tests/integration/wrap.rs`.

use super::*;

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-wrap-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cargo_probes_are_not_compile_units() {
    assert_eq!(CompileArgs::parse(&strings(&["rustc", "-vV"])), None);
    assert_eq!(
        CompileArgs::parse(&strings(&[
            "rustc",
            "-",
            "--crate-name",
            "___",
            "--print=file-names"
        ])),
        None
    );
}

#[test]
fn the_mode_comes_from_the_driver_and_the_flags() {
    let mode = |args: &[&str]| CompileArgs::parse(&strings(args)).unwrap().mode;
    assert_eq!(
        mode(&["rustc", "--crate-name", "a", "--emit=dep-info,metadata"]),
        "check"
    );
    assert_eq!(
        mode(&[
            "rustc",
            "--crate-name",
            "a",
            "--emit=dep-info,metadata,link"
        ]),
        "build"
    );
    assert_eq!(mode(&["rustc", "--crate-name", "a", "--test"]), "test");
    assert_eq!(
        mode(&[
            "/x/clippy-driver",
            "rustc",
            "--crate-name",
            "a",
            "--emit=dep-info,metadata"
        ]),
        "clippy"
    );
}

#[test]
fn a_unit_is_rebuilt_when_its_output_directory_already_holds_its_files() {
    let dir = scratch("rebuilt");
    let args = strings(&[
        "rustc",
        "--crate-name",
        "alpha",
        "--out-dir",
        dir.to_str().unwrap(),
        "-C",
        "extra-filename=-0123abcd",
    ]);
    let unit = CompileArgs::parse(&args).unwrap();
    assert_eq!(unit.extra_filename, "-0123abcd");
    assert!(!unit.built_before());
    // Another unit's files, and a crate whose name only starts the same, do not count.
    fs::write(dir.join("libalpha-ffff0000.rlib"), "").unwrap();
    fs::write(dir.join("libalpha_beta-0123abcd.rlib"), "").unwrap();
    assert!(!unit.built_before());
    fs::write(dir.join("alpha-0123abcd.d"), "").unwrap();
    assert!(unit.built_before());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_test_binary_is_named_by_its_crate() {
    assert_eq!(
        test_binary_crate(Path::new("/t/deps/ignite_core-0f1e2d3c4b5a6978")),
        "ignite_core"
    );
    assert_eq!(test_binary_crate(Path::new("/t/deps/plain")), "plain");
}

#[test]
fn an_integration_test_is_recorded_under_its_package() {
    assert_eq!(
        recorded_name("all", true, Some("app_client")),
        "app_client::all"
    );
    // A unit test has the package's own crate name, and other units keep theirs.
    assert_eq!(
        recorded_name("ignite_core", true, Some("ignite-core")),
        "ignite_core"
    );
    assert_eq!(recorded_name("all", false, Some("app_client")), "all");
    assert_eq!(recorded_name("all", true, None), "all");
}

/// A shim directory holds the test runner and compiler wrapper and no `cargo`, and writing it deletes the `cargo`
/// shim an earlier release left there, so nothing in it can divert a plain `cargo` call.
#[test]
fn a_shim_directory_holds_no_cargo() {
    let dir = scratch("no-cargo");
    for retired in [".ignite-shims", "cargo", "cargo.cmd", "rustc-wrap.cmd"] {
        fs::write(dir.join(retired), "old").unwrap();
    }
    let ignite = dir.join("ignite-exe");
    fs::write(&ignite, "program").unwrap();
    write_shims(&dir, &ignite).unwrap();
    let mut names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.retain(|name| name != "ignite-exe");
    let mut expected = vec![RUNNER_SHIM.to_owned(), RUSTC_WRAP_SHIM.to_owned()];
    expected.sort();
    assert_eq!(names, expected);
    fs::remove_dir_all(&dir).unwrap();
}

/// A shim is the `ignite` executable itself, not a script: Debian's `/bin/sh` drops variables
/// such as `CARGO_BIN_EXE_client-render`, and `cmd.exe` refuses a command line over 8191
/// characters. The shell script an earlier release wrote under the same name is replaced, a
/// second write succeeds, and a new release's executable replaces the shims and outlives the
/// deletion of its directory.
#[test]
fn a_shim_is_the_ignite_executable_and_replaces_an_older_shim() {
    let dir = scratch("exe-shims");
    let shims = dir.join("shims");
    fs::create_dir_all(&shims).unwrap();
    for name in [RUSTC_WRAP_SHIM, RUNNER_SHIM] {
        fs::write(
            shims.join(name),
            "#!/bin/sh\nexec '/gone/ignite' rustc-wrap \"$@\"\n",
        )
        .unwrap();
    }
    let ignite = dir.join("ignite");
    fs::write(&ignite, "program").unwrap();
    write_shims(&shims, &ignite).unwrap();
    for name in [RUSTC_WRAP_SHIM, RUNNER_SHIM] {
        assert_eq!(fs::read_to_string(shims.join(name)).unwrap(), "program");
    }
    write_shims(&shims, &ignite).unwrap();

    // A new release in a directory of its own, which the updater may later delete.
    let release = dir.join("release");
    fs::create_dir_all(&release).unwrap();
    fs::write(release.join("ignite"), "program, newer").unwrap();
    write_shims(&shims, &release.join("ignite")).unwrap();
    fs::remove_dir_all(&release).unwrap();
    for name in [RUSTC_WRAP_SHIM, RUNNER_SHIM] {
        assert_eq!(
            fs::read_to_string(shims.join(name)).unwrap(),
            "program, newer"
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// A copy made where a hard link is impossible keeps the executable's modification time, so the
/// next write knows it and leaves it alone.
#[test]
fn a_copied_shim_keeps_the_executable_modification_time() {
    let dir = scratch("copied-shim");
    let ignite = dir.join("ignite");
    fs::write(&ignite, "program").unwrap();
    fs::write(dir.join("copy"), "program").unwrap();
    keep_modified(&ignite, &dir.join("copy")).unwrap();
    assert!(same_file(&dir.join("copy"), &ignite));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cargo_env_points_cargo_at_the_shims() {
    let env = cargo_env(Path::new("/s"), Path::new("/u/units.jsonl"));
    let wrapper = Path::new("/s").join(RUSTC_WRAP_SHIM).display().to_string();
    assert!(env.contains(&("RUSTC_WRAPPER".to_owned(), wrapper)));
    assert!(env.contains(&(UNITS_ENV.to_owned(), "/u/units.jsonl".to_owned())));
    let (runner, value) = &env[1];
    assert!(runner.starts_with("CARGO_TARGET_") && runner.ends_with("_RUNNER"));
    assert_eq!(runner, &runner.to_uppercase());
    assert_eq!(
        value,
        &Path::new("/s").join(RUNNER_SHIM).display().to_string()
    );
}

#[test]
fn concurrent_write_shims_calls_do_not_race() {
    let dir = scratch("concurrent-shims");
    let ignite = dir.join("ignite-exe");
    fs::write(&ignite, "program").unwrap();
    let shims = dir.join("shims");
    fs::create_dir_all(&shims).unwrap();
    // Seed stale shims so every thread sees a mismatch and rewrites them concurrently.
    fs::write(shims.join(RUSTC_WRAP_SHIM), "stale").unwrap();
    fs::write(shims.join(RUNNER_SHIM), "stale").unwrap();

    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                write_shims(&shims, &ignite).unwrap();
            });
        }
    });

    for name in [RUSTC_WRAP_SHIM, RUNNER_SHIM] {
        assert_eq!(fs::read_to_string(shims.join(name)).unwrap(), "program");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_test_process_names_the_test_nextest_asked_for() {
    let args = strings(&["--exact", "tiers::draws", "--nocapture"]);
    assert_eq!(exact_test(&args), Some("tiers::draws"));
    assert_eq!(exact_test(&strings(&["--list", "--format", "terse"])), None);
    assert_eq!(exact_test(&strings(&["--exact", "--nocapture"])), None);
}
