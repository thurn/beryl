//! Qualifying earlier landings through the shared candidate after a required tip check fails.

use ignite_core::protocol::client::Exit;
use ignite_core::protocol::hub::OpenRegression;
use ignite_core::tipround::TipFallback;
use ignite_core::traits::Error;

use super::*;
use crate::server::Verb;
use crate::testhub::SpyHub;
use crate::tip::round::RoundReply;

const BASE: &str = "aaaa000";
const EARLIER: &str = "bbbb000";
const CULPRIT: &str = "cccc000";
const FAILED: &str = "dddd000";

fn cold_world() -> World {
    let world = World::new();
    *world.work.exact_landing_ranges.lock().unwrap() = true;
    world
        .work
        .add_landing("tk.earlier", &[EARLIER], &["src/other"]);
    world
        .work
        .add_landing("tk.culprit", &[CULPRIT, FAILED], &["src/bad"]);
    let tip = commit(FAILED);
    world.land(&tip);
    let failure = check("bad", 'd');
    world.work.set_outcome(&tip, &failure.check, Outcome::Fail);
    world.work.set_checks(&tip, vec![failure]);
    world
        .work
        .cold_listings
        .lock()
        .unwrap()
        .insert(commit(EARLIER));
    world
}

fn select_earlier(world: &World) {
    let ctx = world.ctx("m-1");
    assert_eq!(
        world.verifier().round(&ctx, 0).unwrap(),
        Some((
            commit(FAILED),
            TipOutcome::Failed {
                checks: vec![name("unit:bad")],
                promoted: None
            },
        ))
    );
    assert_eq!(world.master(), commit(BASE));
    let selected = ctx.hub.tip_candidate().unwrap().unwrap();
    assert_eq!(selected.commit, commit(EARLIER));
    assert_eq!(selected.failed_descendant(), Some(&commit(FAILED)));
}

#[test]
fn cold_ancestor_runs_missing_inputs_and_preserves_the_descendant_failure() {
    let world = cold_world();
    let ancestor = commit(EARLIER);
    let matches = check("bad", 'b');
    let missing = check("other", 'c');
    world
        .work
        .set_checks(&ancestor, vec![matches.clone(), missing.clone()]);
    world.store(&matches.key, Outcome::Pass, "m-2");
    world.store(&check("other", 'e').key, Outcome::Pass, "m-2");
    select_earlier(&world);
    world.hub.set_open_regressions(vec![OpenRegression {
        check: matches.check,
        ticket: ticket("tk.1"),
        off: false,
    }]);

    let mac = world.ctx("m-1");
    let peer = world.ctx("m-2");
    assert_eq!(
        world.verifier().next_candidate(&mac).unwrap(),
        world.verifier().next_candidate(&peer).unwrap()
    );
    assert_eq!(
        world.verifier().round(&peer, 0).unwrap(),
        Some((ancestor.clone(), TipOutcome::Verified))
    );

    assert_eq!(world.master(), ancestor);
    assert_eq!(world.work.runs()[1].2, vec![missing.check]);
    let states = world.hub.tip_states();
    assert_eq!(states[0].commit, commit(FAILED));
    assert_eq!(states[0].state, TipState::Failed);
    assert_eq!(
        states[0].failure.as_ref().unwrap().checks,
        vec![check("bad", 'd').key]
    );
    assert_eq!(states[1].state, TipState::Verified);
    assert_eq!(states[1].failed_descendant.as_ref(), Some(&commit(FAILED)));
    assert_eq!(states[1].regression_passes, Some(Vec::new()));
    assert_eq!(world.hub.regressions()[0].first_bad, commit(FAILED));
    assert_eq!(
        world.hub.tip_candidate().unwrap().unwrap().fallback,
        Some(TipFallback::Exhausted)
    );
}

#[test]
fn failed_ancestor_releases_to_a_strictly_older_landing() {
    let world = cold_world();
    let oldest = commit("abbb000");
    world.work.landings.lock().unwrap().insert(
        0,
        TipLanding {
            ticket: Some(ticket("tk.old")),
            commits: vec![oldest.clone()],
            paths: vec!["docs/x".to_owned()],
            gated_base: None,
        },
    );
    let check = check("other", 'b');
    world.work.set_checks(&oldest, vec![check.clone()]);
    world.work.set_checks(&commit(EARLIER), vec![check.clone()]);
    world
        .work
        .set_outcome(&commit(EARLIER), &check.check, Outcome::Fail);
    select_earlier(&world);

    let ctx = world.ctx("m-1");
    let mut verifier = world.verifier();
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((
            commit(EARLIER),
            TipOutcome::Failed {
                checks: vec![check.check.clone()],
                promoted: None
            }
        ))
    );
    assert_eq!(world.master(), commit(BASE));
    assert_eq!(
        world.verifier().next_target(&ctx).unwrap(),
        Some(oldest.clone())
    );
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((oldest.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), oldest);
    verifier.round(&ctx, 0).unwrap();
    assert!(verifier.round(&ctx, 0).unwrap().is_none());
    assert_eq!(
        world
            .work
            .runs()
            .into_iter()
            .filter(|(_, tip, _, _)| tip == &commit(EARLIER))
            .count(),
        1
    );
}

#[test]
fn cold_ancestor_waits_for_required_platform_results() {
    let world = cold_world();
    let ancestor = commit(EARLIER);
    let mut native = check("other", 'b');
    native.key.platform = Some(Os::Windows);
    native.runnable = false;
    world.work.set_checks(&ancestor, vec![native.clone()]);
    let mut wrong_input = native.key.clone();
    wrong_input.hash = InputHash::new("f".repeat(64)).unwrap();
    world.store(&wrong_input, Outcome::Pass, "m-2");
    select_earlier(&world);

    let checked = world.verifier().round(&world.ctx("m-1"), 0).unwrap();
    assert!(
        matches!(checked, Some((at, TipOutcome::Waiting { checks, .. })) if at == ancestor && checks == [native.check.clone()])
    );
    assert_eq!(world.master(), commit(BASE));
    native.runnable = true;
    world.work.set_checks(&ancestor, vec![native]);
    assert_eq!(
        world
            .verifier()
            .with_host("windows")
            .round(&world.ctx("m-2"), 0)
            .unwrap(),
        Some((ancestor.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), ancestor);
}

#[test]
fn interrupted_ancestor_promotion_recovers_its_verdict_with_the_failed_descendant() {
    let world = cold_world();
    let ancestor = commit(EARLIER);
    world.work.set_checks(&ancestor, vec![check("other", 'b')]);
    select_earlier(&world);
    let ctx = world.ctx("m-1");
    let mut disconnected = ctx.clone();
    disconnected.hub = Arc::new(SpyHub::new(world.hub.clone()).refusing(|method| {
        (method == "tip_verified").then(|| Error::Unreachable("hub restarting".to_owned()))
    }));
    let selected = world.verifier().next_candidate(&ctx).unwrap().unwrap();
    let verb = TipRoundVerb::new(world.work.clone(), "test", "jarvis", None);
    let mut request = TipRoundVerb::request(&selected.commit, Seq(0), &ctx.repo);
    request
        .args
        .push(selected.failed_descendant().unwrap().to_string());
    assert_ne!(verb.run(&disconnected, &request).exit, Exit::Success);
    assert_eq!(world.master(), ancestor);
    assert_eq!(
        world.verifier().next_candidate(&ctx).unwrap(),
        Some(selected)
    );

    let reply = verb.run(&ctx, &request);
    assert_eq!(reply.exit, Exit::Success, "{}", reply.text);
    let record: RoundReply = serde_json::from_value(reply.json.unwrap()).unwrap();
    assert_eq!(record.outcome, TipOutcome::Verified);
    assert_eq!(world.work.runs().len(), 2, "one check at each commit");
    assert_eq!(
        world.hub.tip_states().last().unwrap().failed_descendant,
        Some(commit(FAILED))
    );
}

#[test]
fn a_new_fix_selected_during_ancestor_checks_wins() {
    let world = cold_world();
    let ancestor = commit(EARLIER);
    let fix = commit("eeee000");
    world.work.set_checks(&ancestor, vec![check("other", 'b')]);
    world.work.set_checks(&fix, vec![check("bad", 'e')]);
    select_earlier(&world);
    world.git.set_not_ancestor(&ancestor, &commit(BASE));
    let (git, hub, next) = (world.git.clone(), world.hub.clone(), fix.clone());
    world.work.on_run.lock().unwrap().insert(
        ancestor.clone(),
        Arc::new(move || {
            git.set_tip("staging", next.clone());
            let selected = hub.tip_candidate().unwrap();
            assert!(
                hub.update_tip_candidate(&ignite_core::tipround::TipCandidateUpdate {
                    superseding: false,
                    expected: selected,
                    replacement: ignite_core::tipround::TipCandidate::staging(next.clone()),
                })
                .unwrap()
            );
        }),
    );

    let ctx = world.ctx("m-1");
    let mut verifier = world.verifier();
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((ancestor, TipOutcome::Superseded { by: fix.clone() }))
    );
    assert_eq!(world.master(), commit(BASE));
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((fix.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), fix);
}

#[test]
fn staging_rewrite_drops_the_queued_ancestor() {
    let world = cold_world();
    select_earlier(&world);
    let ancestor = commit(EARLIER);
    let rewritten = commit("eeee000");
    world.git.set_not_ancestor(&ancestor, &rewritten);
    world.land(&rewritten);
    world.work.set_checks(&rewritten, vec![check("bad", 'e')]);

    let ctx = world.ctx("m-1");
    assert_eq!(
        world.verifier().round(&ctx, 0).unwrap(),
        Some((rewritten.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), rewritten);
    assert!(
        world
            .work
            .runs()
            .iter()
            .all(|(_, at, _, _)| at != &ancestor)
    );
}

#[test]
fn an_unrelated_landing_does_not_interrupt_the_ancestor() {
    let world = cold_world();
    let ancestor = commit(EARLIER);
    let later = commit("eeee000");
    world.work.set_checks(&ancestor, vec![check("other", 'b')]);
    world.work.set_checks(&later, vec![check("bad", 'e')]);
    select_earlier(&world);
    world.land(&later);

    let ctx = world.ctx("m-1");
    let mut verifier = world.verifier();
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((ancestor.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), ancestor);
    assert_eq!(
        verifier.round(&ctx, 0).unwrap(),
        Some((later.clone(), TipOutcome::Verified))
    );
    assert_eq!(world.master(), later);
}
