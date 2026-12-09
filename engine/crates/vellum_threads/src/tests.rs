use std::sync::mpsc;
use std::time::Duration;

use super::{registry, spawn_named};

// The registry is process-wide and tests run in parallel, so each test names its threads
// uniquely and looks only for those names.

#[test]
fn a_thread_is_listed_while_it_runs_and_removed_by_join() {
    let (release, wait) = mpsc::channel::<()>();
    let handle = spawn_named("listed-until-joined", move || {
        let _ = wait.recv();
        7
    });
    assert!(registry::running().contains(&"listed-until-joined".to_string()));
    release.send(()).unwrap();
    assert_eq!(handle.join().unwrap(), 7);
    assert!(!registry::running().contains(&"listed-until-joined".to_string()));
}

#[test]
fn join_all_reports_a_thread_blocked_on_a_channel() {
    let (release, wait) = mpsc::channel::<()>();
    let handle = spawn_named("blocked-on-channel", move || {
        let _ = wait.recv();
    });
    let left = registry::join_all(Duration::from_millis(30));
    assert!(left.contains(&"blocked-on-channel".to_string()));
    release.send(()).unwrap();
    handle.join().unwrap();
}

#[test]
fn join_all_removes_a_detached_thread_that_finished() {
    drop(spawn_named("detached-and-done", || ()));
    let left = registry::join_all(Duration::from_secs(5));
    assert!(!left.contains(&"detached-and-done".to_string()));
}

#[test]
fn a_panic_is_returned_by_join() {
    let handle = spawn_named("panics-on-purpose", || panic!("expected"));
    assert!(handle.join().is_err());
    assert!(!registry::running().contains(&"panics-on-purpose".to_string()));
}
