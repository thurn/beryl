//! Compiles `tests/c/header.c`, the C program that tests `include/vellum_client.h`, into a static
//! library. The integration test that calls it links it. A phone build compiles nothing because
//! its tests do not run.
//!
//! It also sets `VELLUM_COMMIT`, the commit the binary is built from, which a bug report records:
//! a bundled app runs from no checkout, so it cannot ask git when it runs. A release build gives
//! the commit in the environment variable of the same name, and `client/.cargo/config.toml` gives
//! a fixed all-zero one to every other build made from `client/`. Without either it is `HEAD`'s, with
//! `-dirty` after it when tracked files had changes. The
//! variable is set for this package only, so a new commit rebuilds `vellum_client` but not the
//! scene or inspect crates it depends on.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    commit();
    embed_effects();
    println!("cargo:rerun-if-changed=tests/c");
    println!("cargo:rerun-if-changed=include/vellum_client.h");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target == "ios" || target == "android" {
        return;
    }
    cc::Build::new()
        .file("tests/c/header.c")
        .include("include")
        .warnings(true)
        .extra_warnings(true)
        .warnings_into_errors(true)
        .cargo_metadata(false)
        .compile("vellum_client_header_test");
    // Passing the C object to every test made the MSVC linker require the client's C exports
    // even in test binaries that never link vellum_client.
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output"));
    println!("cargo:rustc-link-search=native={}", out_dir.display());
}

fn git(args: &[&str]) -> Option<String> {
    Command::new("git")
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

/// Sets `VELLUM_COMMIT` to the environment's `VELLUM_COMMIT` when that is set and not empty (the
/// release build sets it to the commit it releases), and fails the build when it is not 40
/// hexadecimal digits. The swap check gives two such values to build two libraries with
/// different commits from one tree. Otherwise it is `HEAD`'s hash, followed by `-dirty` when a
/// tracked file differs from `HEAD`, so that a report from a build of uncommitted changes does
/// not claim to be of the commit. The build reruns once `HEAD` moves (a commit, a checkout or a
/// fast-forward of the branch it is on) and when this package's source changes, which rebuilds
/// the package anyway. A change elsewhere that leaves this package's source alone is not
/// noticed until one of those happens: watching the whole tree would rebuild this package on
/// every edit to any file.
fn commit() {
    println!("cargo:rerun-if-env-changed=VELLUM_COMMIT");
    if let Some(given) = std::env::var("VELLUM_COMMIT")
        .ok()
        .filter(|value| !value.is_empty())
    {
        assert!(
            given.len() == 40 && given.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "VELLUM_COMMIT must be 40 hexadecimal digits, not {given:?}"
        );
        println!("cargo:rustc-env=VELLUM_COMMIT={given}");
        return;
    }
    println!("cargo:rerun-if-changed=src");
    let commit = match git(&["rev-parse", "HEAD"]) {
        Some(head) if dirty() => format!("{head}-dirty"),
        Some(head) => head,
        None => "unknown".to_owned(),
    };
    println!("cargo:rustc-env=VELLUM_COMMIT={commit}");
    let mut watched = vec![
        "HEAD".to_owned(),
        "logs/HEAD".to_owned(),
        "packed-refs".to_owned(),
    ];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watched.push(branch);
    }
    for name in watched {
        // A missing file would rerun this every build.
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", &name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
}

/// Whether a tracked file differs from `HEAD`. Untracked files are left out: a build tree holds
/// many that are not the program's source.
fn dirty() -> bool {
    git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|out| !out.is_empty())
}

/// Lists the files to embed in the standalone app, including every newly added definition.
fn embed_effects() {
    const DIRECTORY: &str = "../../../data/client/effects";
    println!("cargo:rerun-if-changed={DIRECTORY}");
    let mut paths: Vec<_> = std::fs::read_dir(DIRECTORY)
        .expect("effect definitions")
        .map(|entry| entry.expect("effect file").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && path.file_stem().and_then(|stem| stem.to_str()) != Some("palette")
        })
        .collect();
    paths.sort_unstable();
    let mut source = String::from("[\n");
    for path in paths {
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .expect("UTF-8 effect name");
        let file = format!("/{DIRECTORY}/{name}.json");
        writeln!(
            source,
            "({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {file:?}))),"
        )
        .expect("write embedded effect");
    }
    source.push_str("]\n");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output"));
    std::fs::write(output.join("effects.rs"), source).expect("write effect file list");
}
