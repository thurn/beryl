//! Exercises the resume check through a packaged host and its bundled stub library.

mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A packaged host with the stub library as its seed: the host, and the seed's version folder.
fn package(root: &Path) -> (PathBuf, PathBuf) {
    let (bin, library, version) = if cfg!(target_os = "macos") {
        (
            root.join("Contents/MacOS"),
            root.join("Contents/Frameworks"),
            root.join("Contents/Resources/seed"),
        )
    } else {
        (root.to_owned(), root.join("seed"), root.join("seed"))
    };
    for dir in [&bin, &library, &version] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let built = Path::new(env!("CARGO_BIN_EXE_vellum_desktop"));
    let executable = bin.join(built.file_name().unwrap());
    std::fs::copy(built, &executable).unwrap();
    std::fs::copy(support::stub_ok(), library.join(support::LIBRARY)).unwrap();
    (executable, version.canonicalize().unwrap())
}

fn check(root: &Path, executable: &Path, version: &Path, save: &str) -> Output {
    let path = root.join("save.json");
    std::fs::write(&path, save).unwrap();
    let home = root.join("home");
    let output = Command::new(executable)
        .arg("--check-resume")
        .arg(&path)
        .arg(root.join("data"))
        .arg(version)
        .env("HOME", &home)
        .env("APPDATA", &home)
        .env("XDG_DATA_HOME", &home)
        .output()
        .unwrap();
    assert!(
        !home.exists(),
        "a resume check must leave launch state alone"
    );
    output
}

#[test]
fn the_packaged_host_runs_the_resume_check_of_its_library() {
    let scratch = support::Scratch::new("check-resume");
    let root = scratch.path();
    let (executable, version) = package(root);

    let passed = check(root, &executable, &version, "ok, the game as played");
    assert!(
        passed.status.success(),
        "{}",
        String::from_utf8_lossy(&passed.stderr)
    );

    let failed = check(root, &executable, &version, "a diverged game");
    assert!(!failed.status.success());
    let said = String::from_utf8_lossy(&failed.stderr);
    assert!(said.contains("the stub's board differs"), "{said}");
}
