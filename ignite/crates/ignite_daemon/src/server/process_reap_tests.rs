//! These tests inspect Unix zombie processes, which remain until a parent waits.

use super::*;

/// The process table's state letters for `pid`, empty once it is gone.
fn state(pid: u32) -> String {
    let out = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn a_dropped_verb_process_is_reaped() {
    let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    let pid = child.id();
    reap_in_background(child).unwrap().join().unwrap();
    assert_eq!(state(pid), "", "the process is still in the process table");
}

#[test]
fn an_unreaped_process_stays_a_zombie() {
    // Guards the test above: without a wait, the state is `Z`.
    let child = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    let pid = child.id();
    while !state(pid).starts_with('Z') {
        std::thread::yield_now();
    }
    drop(child);
    assert!(state(pid).starts_with('Z'));
}
