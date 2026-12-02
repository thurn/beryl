//! Saved work that arrives as a bundle file is pushed to the remote ref from another clone.

mod support;

use ignite_core::traits::Error;
use ignite_git::bundle;
use support::{Scratch, commit_all, git, remote_and_clone, write};

const SAVED: &str = "refs/ignite/tickets/T1";

#[test]
fn a_bundle_of_new_commits_is_pushed_to_the_saved_ref() {
    let scratch = Scratch::new("bundle-push");
    let (remote, hub) = remote_and_clone(&scratch);
    // The worker's clone: two commits on top of what the remote has.
    git(
        &scratch.0,
        &["clone", "--quiet", remote.to_str().unwrap(), "worker"],
    );
    let worker = scratch.path("worker");
    support::configure(&worker);
    write(&worker, "b.txt", "two\n");
    commit_all(&worker, "second");
    write(&worker, "c.txt", "three\n");
    let tip = commit_all(&worker, "third");
    let file = scratch.path("work.bundle");
    git(
        &worker,
        &[
            "bundle",
            "create",
            "--quiet",
            file.to_str().unwrap(),
            "origin/main..HEAD",
        ],
    );

    let pushed = bundle::push(&hub, &file, "origin", SAVED).unwrap();
    assert_eq!(pushed, tip);
    assert_eq!(
        git(&remote, &["rev-parse", SAVED]).trim(),
        tip.as_str(),
        "the remote ref holds the bundle's head"
    );
    // The hub's clone gained no ref.
    assert_eq!(git(&hub, &["for-each-ref", "refs/ignite"]), "");

    // Pushing again, as after a rebase, replaces the ref.
    let again = bundle::push(&hub, &file, "origin", SAVED).unwrap();
    assert_eq!(again, tip);
}

#[test]
fn a_bundle_that_is_not_one_or_lacks_its_base_is_invalid() {
    let scratch = Scratch::new("bundle-invalid");
    let (_, hub) = remote_and_clone(&scratch);
    let junk = scratch.path("junk.bundle");
    std::fs::write(&junk, b"not a bundle").unwrap();
    assert!(matches!(
        bundle::push(&hub, &junk, "origin", SAVED),
        Err(Error::Invalid(_))
    ));
    // A bundle built on a commit the hub's clone has never seen.
    let other = scratch.path("other");
    std::fs::create_dir_all(&other).unwrap();
    support::init(&other);
    write(&other, "x.txt", "x\n");
    commit_all(&other, "base");
    write(&other, "y.txt", "y\n");
    commit_all(&other, "next");
    let thin = scratch.path("thin.bundle");
    git(
        &other,
        &[
            "bundle",
            "create",
            "--quiet",
            thin.to_str().unwrap(),
            "HEAD~1..HEAD",
        ],
    );
    assert!(matches!(
        bundle::push(&hub, &thin, "origin", SAVED),
        Err(Error::Invalid(_))
    ));
}
