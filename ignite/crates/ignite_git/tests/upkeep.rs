//! The daemon's pass over the shared object store: it repacks a store that has grown past Git's
//! limits even when the checkout's own configuration turns automatic repacking off, and leaves
//! a compact store alone.

mod support;

use ignite_git::upkeep::{self, Objects, PACK_LIMIT};
use support::{Scratch, commit_all, git, init, write};

#[test]
fn a_store_past_the_pack_limit_is_repacked_despite_local_settings() {
    let scratch = Scratch::new("upkeep");
    let repo = scratch.path("repo");
    std::fs::create_dir_all(&repo).unwrap();
    init(&repo);
    git(&repo, &["config", "gc.auto", "0"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    for i in 0..=PACK_LIMIT {
        write(&repo, &format!("f{i}"), &i.to_string());
        commit_all(&repo, &format!("c{i}"));
        git(&repo, &["repack", "--quiet"]);
    }
    let grown = upkeep::count(&repo).unwrap();
    assert!(grown.over_limits(), "{grown:?}");

    upkeep::run(&repo).unwrap();
    assert_eq!(
        upkeep::count(&repo).unwrap(),
        Objects { loose: 0, packs: 1 }
    );
    assert!(
        repo.join(".git/objects/info/commit-graph").is_file(),
        "the repack wrote no commit graph"
    );

    upkeep::run(&repo).unwrap();
    assert_eq!(
        upkeep::count(&repo).unwrap(),
        Objects { loose: 0, packs: 1 }
    );
}
