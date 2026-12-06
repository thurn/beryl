//! A verb run again in a new process under the same handle counts its `host-run` calls from 1
//! again, so its request IDs repeat those of the process that died.

use super::*;

#[test]
fn a_reused_request_id_for_another_command_starts_that_command() {
    let db = database();
    let runs = runs_folder("reused-id");
    let handle = running(&db, "L-7");
    let first = daemon(&db, &runs, None);
    let listing = run_call(&handle, 11, T0);
    let old = until_started(|| send(&first.registry, &listing));
    drop(first);

    // The landing's process died and the landing runs again in a new process, whose eleventh
    // call is a different command: it must not be handed the first process's run.
    let second = daemon(&db, &runs, None);
    assert!(send(&second.registry, &hello(&handle)).unwrap().running);
    let mut other = run_call(&handle, 11, T0);
    other.spec.args = vec!["uv".to_owned(), "list".to_owned(), "counts".to_owned()];
    let new = until_started(|| send(&second.registry, &other));
    assert_ne!(new, old);
    assert_eq!(second.starter.begun(), 1);
    // Repeating the new call finds the new run.
    assert_eq!(started(send(&second.registry, &other).unwrap()), new);
    assert_eq!(second.starter.begun(), 1);
    let _ = fs::remove_dir_all(&runs);
}
