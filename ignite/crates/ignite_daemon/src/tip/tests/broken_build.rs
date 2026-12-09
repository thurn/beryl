//! A tip that does not compile, made by two landings that each compiled alone, is reverted.
//!
//! Two landings gated on the same base each grew one fixed-size array by one entry. Replayed
//! one over the other, the array held one entry more than its size, and the product its build
//! check needs failed to build. The build check reported only that its product failed, so every
//! round waited on it and the broken-build revert never ran. Here `tk.50` and `tk.51` both
//! change `src/protocol/lib.rs`, each builds alone, and the build of `deps` that the build check
//! `vet:all` needs fails at the tip.

use std::path::PathBuf;

use ignite_core::fakes::FakeBuilds;
use ignite_core::protocol::Usage;
use ignite_core::traits::{BuildResult, RevertOutcome};

use super::fake::tree_at;
use super::*;

const TYPE_ERROR: &str = "\
error[E0308]: mismatched types
  --> src/protocol/lib.rs:40:36
   |
40 | pub const DECKS: [DeckChoice; 7] = [
   |                                    ^ expected an array with a size of 7, found one with a size of 8
error: could not compile `protocol` (lib) due to 1 previous error
";

const DISK_FULL: &str = "\
error: failed to write `target/debug/deps/libprotocol.rmeta`: No space left on device (os error 28)
error: could not compile `protocol` (lib) due to 1 previous error
";

/// The build check, reading every file under `src`.
fn build_check() -> TipCheck {
    let mut check = check("all", 'f');
    check.check = name("vet:all");
    check.key.check = check.check.clone();
    check.family = "vet".to_owned();
    check.inputs = vec!["src".to_owned()].into();
    check.kind = TipCheckKind::Build;
    check
}

/// A file holding `text`, as the build manager keeps a failed build's output.
fn build_output(case: &str, text: &str) -> PathBuf {
    let path = ignite_core::test_files::temp_dir().join(format!("tip-build-{case}.txt"));
    std::fs::write(&path, text).unwrap();
    path
}

/// The two landings, with the build of `deps` at the tip `cccc000` failing with `output`. A
/// revert of the second landing is scripted as `eeee000`, where the build succeeds.
fn two_landings(output: PathBuf) -> (World, Context, Commit) {
    let world = World::new();
    let tip = commit("cccc000");
    world.land(&tip);
    world
        .work
        .add_landing("tk.50", &["bbbb000"], &["src/protocol/lib.rs"]);
    world
        .work
        .add_landing("tk.51", &["cccc000"], &["src/protocol/lib.rs"]);
    world
        .git
        .set_subject(&commit("cccc000"), "feat: a seventh deck");
    let build = build_check();
    world.work.set_checks(&tip, vec![build.clone()]);
    world
        .work
        .products
        .lock()
        .unwrap()
        .insert(build.check, "deps".to_owned());
    let builds = Arc::new(FakeBuilds::default());
    builds.script(
        &tree_at(&tip),
        "deps",
        BuildResult::Failed {
            output,
            usage: Usage::default(),
        },
    );
    world.git.script_revert(RevertOutcome::Clean {
        commit: commit("eeee000"),
    });
    let mut ctx = world.ctx("m-1");
    ctx.builds = builds;
    ctx.config.repository.green = Some("green".to_owned());
    ctx.config.revert.broken_build = true;
    (world, ctx, tip)
}

fn staging_pushes(world: &World) -> Vec<Commit> {
    world
        .git
        .pushes()
        .into_iter()
        .filter(|(_, _, branch)| branch == "staging")
        .map(|(_, at, _)| at)
        .collect()
}

#[test]
fn a_tip_that_does_not_compile_reverts_the_landing_that_broke_it() {
    let output = build_output("type-error", TYPE_ERROR);
    let (world, ctx, tip) = two_landings(output.clone());

    let outcome = world
        .verifier()
        .pausing_with(Arc::new(|_| {}))
        .verify(&ctx, &tip)
        .unwrap();

    assert_eq!(
        outcome,
        TipOutcome::Failed {
            checks: vec![name("vet:all")],
            promoted: None,
        }
    );
    assert!(world.hub.regressions().is_empty());
    assert_eq!(staging_pushes(&world), vec![commit("eeee000")]);
    let reverted = world.hub.reverted_landings();
    assert_eq!(reverted.len(), 1);
    assert_eq!(reverted[0].ticket, Some(ticket("tk.51")));
    assert_eq!(reverted[0].landed, vec![commit("cccc000")]);
    assert_eq!(reverted[0].revert, commit("eeee000"));
    // The search built the first landing alone, where the build check passed.
    let at: Vec<Commit> = world.work.runs().into_iter().map(|run| run.1).collect();
    assert!(at.contains(&commit("bbbb000")), "{at:?}");
    let _ = std::fs::remove_file(output);
}

/// A build that ran out of disk is the machine's fault, not the source's: the round waits for
/// a build that can finish, and blames and reverts nothing.
#[test]
fn a_build_the_machine_failed_waits_and_reverts_nothing() {
    let output = build_output("disk-full", DISK_FULL);
    let (world, ctx, tip) = two_landings(output.clone());

    let outcome = world
        .verifier()
        .pausing_with(Arc::new(|_| {}))
        .verify(&ctx, &tip)
        .unwrap();

    assert!(
        matches!(&outcome, TipOutcome::Waiting { checks, .. } if checks == &[name("vet:all")]),
        "{outcome:?}"
    );
    assert!(staging_pushes(&world).is_empty());
    assert!(world.hub.reverted_landings().is_empty());
    assert!(world.hub.regressions().is_empty());
    let _ = std::fs::remove_file(output);
}
