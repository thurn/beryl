//! A real Cargo build through the compiler wrapper and the test runner of the `ignite`
//! executable.

use std::fs;
use std::path::{Path, PathBuf};

use ignite_core::protocol::hub::CompileUnit;
use ignite_daemon::wrap::{RUN_MODE, cargo_env, write_shims};

fn scratch(name: &str) -> PathBuf {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-wrap-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A workspace of two independent library crates, `alpha` and `beta`, each with one test and a
/// feature `extra` that does nothing.
fn fixture(root: &Path) -> PathBuf {
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(
        workspace.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = [\"alpha\", \"beta\"]\n",
    )
    .unwrap();
    for name in ["alpha", "beta"] {
        let src = workspace.join(name).join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(
            workspace.join(name).join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
                 [features]\nextra = []\n"
            ),
        )
        .unwrap();
        fs::write(
            src.join("lib.rs"),
            "pub fn one() -> u32 { 1 }\n#[test]\nfn works() { assert_eq!(one(), 1); }\n",
        )
        .unwrap();
    }
    workspace
}

fn cargo(workspace: &Path, shims: &Path, units: &Path, args: &[&str]) {
    let mut command = crate::bin::isolated_command(env!("CARGO"));
    command
        .args(args)
        .arg("--quiet")
        .current_dir(workspace)
        .env("CARGO_TARGET_DIR", workspace.join("target"))
        .env("CARGO_INCREMENTAL", "1");
    // Settings of the Cargo running this test must not reach the fixture's build.
    for name in [
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTFLAGS",
        "CARGO_BUILD_RUSTC_WRAPPER",
    ] {
        command.env_remove(name);
    }
    command.envs(cargo_env(shims, units));
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "cargo {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn read_units(path: &Path) -> Vec<CompileUnit> {
    let units = fs::read_to_string(path).unwrap_or_default();
    let _ = fs::remove_file(path);
    units
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn a_build_through_the_wrapper_records_each_unit_and_only_the_touched_one_again() {
    let root = scratch("build");
    let workspace = fixture(&root);
    let shims = root.join("shims");
    write_shims(&shims, crate::bin::ignite_path()).unwrap();
    let units = root.join("units.jsonl");

    cargo(&workspace, &shims, &units, &["build"]);
    let mut first = read_units(&units);
    first.sort_by(|a, b| a.crate_name.cmp(&b.crate_name));
    let names: Vec<_> = first.iter().map(|u| u.crate_name.as_str()).collect();
    assert_eq!(names, ["alpha", "beta"]);
    for unit in &first {
        assert_eq!(unit.mode, "build");
        assert!(!unit.rebuilt, "{unit:?}");
        assert_eq!(unit.hash_changed, Some(false), "{unit:?}");
        assert!(unit.cpu_s > 0.0);
        // Only macOS counts instructions; Windows and Linux record CPU time alone.
        assert!(!cfg!(target_os = "macos") || unit.instructions.unwrap_or(0.0) > 0.0);
    }

    // Touch one crate: only it compiles again, and it counts as rebuilt.
    let lib = workspace.join("beta").join("src").join("lib.rs");
    let text = fs::read_to_string(&lib).unwrap();
    fs::write(&lib, format!("{text}pub fn two() -> u32 {{ 2 }}\n")).unwrap();
    cargo(&workspace, &shims, &units, &["build"]);
    let second = read_units(&units);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_eq!(second[0].crate_name, "beta");
    assert!(second[0].rebuilt);

    // Nothing changed: nothing compiles and nothing is recorded.
    cargo(&workspace, &shims, &units, &["build"]);
    assert!(read_units(&units).is_empty());

    // A feature changes the unit's hash: the crate is cold, but held under the old hash.
    cargo(
        &workspace,
        &shims,
        &units,
        &["build", "-p", "beta", "--features", "extra"],
    );
    let featured = read_units(&units);
    assert_eq!(featured.len(), 1, "{featured:?}");
    assert!(!featured[0].rebuilt);
    assert_eq!(featured[0].hash_changed, Some(true));

    // Tests: the test builds are recorded in test mode, and each test process by the runner.
    cargo(&workspace, &shims, &units, &["test", "--lib"]);
    let tests = read_units(&units);
    let mut built: Vec<_> = tests
        .iter()
        .filter(|u| u.mode == "test")
        .map(|u| u.crate_name.as_str())
        .collect();
    built.sort_unstable();
    assert_eq!(built, ["alpha", "beta"]);
    // A library's unit tests are a crate new to the tree, though the library is there.
    assert!(
        tests
            .iter()
            .filter(|u| u.mode == "test")
            .all(|u| u.hash_changed == Some(false)),
        "{tests:?}"
    );
    let mut ran: Vec<_> = tests
        .iter()
        .filter(|u| u.mode == RUN_MODE)
        .map(|u| u.crate_name.as_str())
        .collect();
    ran.sort_unstable();
    assert_eq!(ran, ["alpha", "beta"]);
    fs::remove_dir_all(&root).unwrap();
}

/// Cargo gives an integration test of a package with a `client-render` binary the variable
/// `CARGO_BIN_EXE_client-render`. Debian's `/bin/sh` drops variables whose names are not shell
/// names, so the shell-script shims of earlier releases broke the compile of such a test. The
/// shims are the executable itself, and replace those scripts.
#[test]
fn a_test_sees_cargo_variables_whose_names_are_not_shell_names() {
    let root = scratch("hyphen");
    let workspace = root.join("workspace");
    let package = workspace.join("render-kit");
    fs::create_dir_all(package.join("src")).unwrap();
    fs::create_dir_all(package.join("tests")).unwrap();
    fs::write(
        workspace.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = [\"render-kit\"]\n",
    )
    .unwrap();
    fs::write(
        package.join("Cargo.toml"),
        "[package]\nname = \"render-kit\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [[bin]]\nname = \"client-render\"\npath = \"src/main.rs\"\ntest = false\n",
    )
    .unwrap();
    fs::write(
        package.join("src").join("main.rs"),
        "fn main() { println!(\"rendered\"); }\n",
    )
    .unwrap();
    fs::write(
        package.join("tests").join("pictures.rs"),
        "#[test]\nfn renders() {\n    let out = std::process::Command::new(env!(\"CARGO_BIN_EXE_client-render\"))\n        .output()\n        .unwrap();\n    assert_eq!(out.stdout, b\"rendered\\n\");\n}\n",
    )
    .unwrap();

    // The shell-script shims an earlier release wrote, which the new shims replace.
    let shims = root.join("shims");
    fs::create_dir_all(&shims).unwrap();
    let ignite = crate::bin::ignite_path();
    for (name, verb) in [
        (ignite_daemon::wrap::RUSTC_WRAP_SHIM, "rustc-wrap"),
        (ignite_daemon::wrap::RUNNER_SHIM, "runner"),
    ] {
        let script = format!("#!/bin/sh\nexec '{}' {verb} \"$@\"\n", ignite.display());
        fs::write(shims.join(name), script).unwrap();
    }
    write_shims(&shims, ignite).unwrap();
    let units = root.join("units.jsonl");

    cargo(&workspace, &shims, &units, &["test", "--test", "pictures"]);
    let recorded = read_units(&units);
    let pictures = |mode: &str| {
        recorded
            .iter()
            .any(|u| u.mode == mode && u.crate_name == "render-kit::pictures")
    };
    assert!(pictures("test"), "{recorded:?}");
    assert!(pictures(RUN_MODE), "{recorded:?}");
    fs::remove_dir_all(&root).unwrap();
}
