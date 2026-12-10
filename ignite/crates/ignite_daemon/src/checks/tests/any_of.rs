//! A family declared `platforms = { any_of = [...] }`: tip verification needs a pass only on
//! its first listed system, and a landing gate considers it only when the change touches its
//! `dispatch_paths`.

use super::*;
use ignite_core::protocol::hub::RunStage;

fn tree() -> TreeId {
    TreeId::new("tree-01").unwrap()
}

fn manifest(extra: &str) -> String {
    format!(
        "[family.package]\nkind = \"regression\"\nadapter = \"jsonl\"\n\
         platforms = {{ any_of = [\"linux\", \"macos\"] }}\nlist = \"lister\"\n\
         run = \"runner {{checks}}\"\ninputs = [\"src\"]\n{extra}\n\
         [family.unit]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = [\"macos\"]\n\
         list = \"lister\"\nrun = \"runner {{checks}}\"\ninputs = [\"src\"]\n"
    )
}

fn landing() -> RunOptions {
    RunOptions {
        verb: "land".to_owned(),
        class: Class::Land,
        stage: RunStage::Gate,
        rerun: false,
        ticket: Some("tk.7".parse().unwrap()),
        session: None,
        reserve: None,
    }
}

/// Tip verification keys the family for Linux alone, on a Mac that could run it and on the
/// Linux machine that does, so a Mac never schedules it in a tip round.
#[test]
fn tip_verification_keys_an_any_of_family_only_for_its_home_platform() {
    let mut world = world(&manifest(""), &[], FakeHistory::default());
    *world.launcher.listing.lock().unwrap() =
        "{\"check\": \"package:a\"}\n{\"check\": \"unit:b\"}\n".to_owned();
    let keys = |checks: &Checks, ctx: &Context| -> Vec<(String, Option<Os>, bool)> {
        let set = checks.regression_checks(ctx, &tree()).unwrap();
        assert!(set.unlisted.is_empty(), "{:?}", set.unlisted);
        set.checks
            .iter()
            .filter(|c| c.family == "package")
            .map(|c| (c.check.as_str().to_owned(), c.key.platform, c.runnable))
            .collect()
    };
    assert_eq!(
        keys(&world.checks, &world.ctx),
        [("package:a".to_owned(), Some(Os::Linux), false)]
    );
    Arc::get_mut(&mut world.checks).unwrap().settings.os = Os::Linux;
    assert_eq!(
        keys(&world.checks, &world.ctx),
        [("package:a".to_owned(), Some(Os::Linux), true)]
    );
}

/// The family reads `src`, which the change edits, but only `unit` is scoped until the change
/// also touches the family's `dispatch_paths`.
#[test]
fn a_landing_gate_considers_an_any_of_family_only_through_its_dispatch_paths() {
    let scoped = |changed: &[&str]| {
        let world = world(
            &manifest("dispatch_paths = [\"packaging/**\"]"),
            changed,
            FakeHistory::default(),
        );
        *world.launcher.listing.lock().unwrap() =
            "{\"check\": \"package:a\"}\n{\"check\": \"unit:b\"}\n".to_owned();
        let gated = world.checks.gate(&world.ctx, &tree(), &landing());
        let mut seen = gated.scoped.clone();
        seen.extend(gated.run.out_of_scope);
        seen.sort();
        (gated.scoped, seen)
    };
    let (inputs_only, seen) = scoped(&["src"]);
    assert_eq!(inputs_only, ["unit"]);
    assert_eq!(
        seen,
        ["unit"],
        "the family is not even judged by its inputs"
    );
    let (with_paths, _) = scoped(&["src", "packaging/windows.toml"]);
    assert_eq!(with_paths, ["package", "unit"]);
}
