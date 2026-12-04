//! Launches the CLI without the cloud session or worker identity that started the test suite.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use ignite_core::protocol::cloud::CLOUD_DIR_VARIABLE;
use ignite_core::test_files;
use ignite_daemon::supervise::SupervisedLauncher;

/// The executable path for APIs that take a path, such as the supervisor and Cargo shims.
pub fn ignite_path() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_ignite"))
}

pub fn ignite_bin() -> Command {
    isolated_command(ignite_path())
}

/// Also used for the copied binary in the restart drill and for Cargo starting test shims.
pub fn isolated_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    // Unsetting the variable would still let the CLI find /run/ignite-cloud/session.json.
    let cloud_dir = test_files::temp_dir().join("no-cloud");
    command.env(CLOUD_DIR_VARIABLE, cloud_dir.to_str().unwrap());
    for name in [
        "IGNITE_SESSION",
        "CLAUDE_CODE_HOST_SESSION_ID",
        "CLAUDE_CODE_SESSION_ID",
        "CODEX_THREAD_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
    ] {
        command.env_remove(name);
    }
    command
}

/// This launcher invokes the fixed `supervise` subcommand, which runs a test's spec file.
pub fn supervisor(root: &Path) -> SupervisedLauncher {
    SupervisedLauncher::new(ignite_path(), root.join("runs"))
}

#[test]
fn tests_use_the_shared_ignite_executable_helper() {
    // Walk the test sources so a new integration test file is checked automatically.
    let tests = Path::new("ignite/crates/ignite_cli/tests");
    check_sources(tests, &tests.join("integration/bin.rs"));
}

fn check_sources(dir: &Path, helper: &Path) {
    for entry in test_files::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = dir.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            check_sources(&path, helper);
        } else if path != helper && path.extension().is_some_and(|ext| ext == "rs") {
            let source = test_files::read_to_string(&path).unwrap();
            assert!(
                !source.contains("CARGO_BIN_EXE_ignite"),
                "{} must use the shared Ignite executable helper",
                path.display()
            );
        }
    }
}
