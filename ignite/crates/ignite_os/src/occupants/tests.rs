//! Tests of `occupants` on macOS and Linux, which read the same facts from different places.

use std::fs;
use std::process::Command;
use std::time::Duration;

use super::Occupants;
use crate::Native;

#[test]
fn finds_a_process_by_its_working_directory_and_ends_it() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-occupants-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let mut child = Command::new("/bin/sleep")
        .arg("1000")
        .current_dir(&dir)
        .spawn()
        .unwrap();
    let found = Native.occupants(&dir).unwrap();
    assert_eq!(
        found.iter().map(|o| o.pid).collect::<Vec<_>>(),
        vec![child.id()]
    );
    assert_eq!(Native.parent(child.id()), Some(std::process::id()));

    let killed = Native.end(&[child.id()], Duration::from_secs(3)).unwrap();
    assert!(killed.is_empty(), "sleep exits on SIGTERM");
    assert!(!child.wait().unwrap().success());
    assert!(Native.occupants(&dir).unwrap().is_empty());
    fs::remove_dir_all(&dir).unwrap();
}

/// A shell that starts `sleep` in the background and prints its PID, so the grandchild is
/// known to exist once the line is read.
fn shell_with_a_background_sleep() -> (std::process::Child, u32) {
    use std::io::BufRead;
    let mut shell = Command::new("/bin/sh")
        .args(["-c", "/bin/sleep 1000 & echo $!; wait"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufReader::new(shell.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (shell, line.trim().parse().unwrap())
}

#[test]
fn lists_what_runs_under_a_process_leaving_out_the_branch_of_the_asker() {
    let me = std::process::id();
    let (mut waiting, sleep) = shell_with_a_background_sleep();
    let (mut hook, asker) = shell_with_a_background_sleep();
    let found = Native.live_descendants(me, Some(asker)).unwrap();
    assert!(found.contains(&waiting.id()), "{found:?}");
    assert!(found.contains(&sleep), "a grandchild counts: {found:?}");
    assert!(!found.contains(&hook.id()), "{found:?}");
    assert!(!found.contains(&asker), "{found:?}");
    // An `exclude` that is not under the root leaves nothing out.
    let all = Native.live_descendants(me, Some(1)).unwrap();
    assert!(all.contains(&hook.id()) && all.contains(&asker), "{all:?}");
    // A process waiting to be reaped no longer counts.
    Native
        .end(&[sleep, asker, waiting.id()], Duration::from_secs(3))
        .unwrap();
    assert!(!Native.children(me).unwrap().contains(&waiting.id()));
    waiting.wait().unwrap();
    hook.wait().unwrap();
}
