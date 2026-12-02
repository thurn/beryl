//! `ignite test <names>` when a family it needs cannot be listed.

use super::*;

use ignite_core::traits::BuildResult;

/// A failed build of the product a family's `list` needs leaves that family unlisted, so a word
/// that matches no listed check may still name one of its checks. On 2026-12-01 a compile error
/// in the Rust test build made `ignite test` answer `no check matches <name>` within seconds
/// for every Rust test, by its bare name or its `rust:` path, and the failed build went unseen.
#[test]
fn test_reports_a_failed_listing_build_instead_of_refusing_the_names() {
    let world = jsonl_world();
    let request = |args: &[&str]| Request {
        verb: "test".to_owned(),
        args: args.iter().map(|s| (*s).to_owned()).collect(),
        cwd: world.dir.join("sub"),
        session: None,
        wait_s: 1,
        pid: None,
    };
    let verb = TestVerb {
        checks: world.checks.clone(),
        express: None,
    };
    let reply = verb.run(&world.ctx, &request(&["it:b"]));
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    // The tree changes, so no kept listing serves it, and the product every family's `list`
    // needs no longer builds.
    world
        .git
        .set_object("src", Oid::new("e".repeat(40)).unwrap());
    world.builds.script(
        &TreeId::new("tree-01").unwrap(),
        "deps",
        BuildResult::Failed {
            output: world.dir.join("deps.log"),
            usage: Usage::default(),
        },
    );

    for word in ["unit:a", "b"] {
        let reply = verb.run(&world.ctx, &request(&[word]));
        assert_eq!(reply.exit, Exit::CheckFailed, "{word}: {}", reply.text);
        assert!(
            !reply.text.contains("no check matches"),
            "{word}: {}",
            reply.text
        );
        assert!(
            reply.text.contains("BUILD    deps failed"),
            "{}",
            reply.text
        );
        assert!(
            reply
                .text
                .contains("UNLISTED unit: listing it needs deps, which failed to build"),
            "{}",
            reply.text
        );
        assert!(
            reply
                .text
                .contains(&format!("unknown  {word} matched no listed check")),
            "{}",
            reply.text
        );
    }
}
