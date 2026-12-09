//! One app per data folder: a second lock on a held folder fails.

use vellum_shell::{InstanceLock, Taken};

#[test]
fn a_second_acquire_fails_while_the_first_is_held_and_succeeds_after_it_is_dropped() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("data");
    let first = InstanceLock::acquire(&dir).expect("the first lock");
    assert_eq!(InstanceLock::acquire(&dir).unwrap_err(), Taken);
    drop(first);
    InstanceLock::acquire(&dir).expect("the lock is free after the first is dropped");
}

#[test]
fn another_folder_is_not_affected() {
    let temp = tempfile::tempdir().unwrap();
    let _a = InstanceLock::acquire(&temp.path().join("a")).unwrap();
    InstanceLock::acquire(&temp.path().join("b")).expect("a different folder locks");
}
