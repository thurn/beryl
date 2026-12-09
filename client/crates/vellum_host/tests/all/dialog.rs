//! The native error dialog's guard. The modal alert itself cannot be driven without a window
//! server and a person to press OK, so this tests only that `VELLUM_NO_DIALOG` replaces it with
//! a line on standard error.

use std::process::Command;

use vellum_host::dialog;

const TEXT: &str = "Vellum found no graphics card it can draw with.";

#[test]
fn no_dialog_prints_the_error_and_returns() {
    // The harness names a test by its module path without the crate's name.
    let module = module_path!().split_once("::").map_or("", |(_, path)| path);
    let name = format!("{module}::error_in_a_child_process");
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            name.as_str(),
            "--exact",
            "--ignored",
            "--quiet",
            "--nocapture",
        ])
        .env(dialog::NO_DIALOG, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "the child failed: {output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("Vellum: {TEXT}")),
        "standard error: {stderr}"
    );
}

/// Run only by `no_dialog_prints_the_error_and_returns`, with `VELLUM_NO_DIALOG` set.
#[test]
#[ignore = "run in a child process with VELLUM_NO_DIALOG set"]
fn error_in_a_child_process() {
    assert!(
        std::env::var_os(dialog::NO_DIALOG).is_some(),
        "would open a modal"
    );
    dialog::error("Vellum", TEXT);
}
