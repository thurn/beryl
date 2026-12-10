//! A failed tip round waits for a tree while its replacement becomes the selected candidate.

use ignite_core::protocol::hub::{Landed, RegressionRepair};
use ignite_core::protocol::tickets::LandedWork;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Evidence {
    Complete,
    Missing,
    OutsideCandidate,
    GateBeforeFailure,
    AnotherFailure,
}

fn old_round_with_repair(evidence: Evidence) {
    let target: Commit = "bbbb000".parse().unwrap();
    let repair: Commit = "cccc000".parse().unwrap();
    let selected: Commit = "dddd000".parse().unwrap();
    let platform = Os::current();
    let machine = TipMachine::with_work(
        &format!("repair-supersedes-attribution-{evidence:?}"),
        OneCheck {
            fail_at: Some(target.clone()),
            changed_at: Some(selected.clone()),
            other_failure: evidence == Evidence::AnotherFailure,
            platform,
            ..OneCheck::default()
        },
    );
    let ctx = machine.threads.ctx.clone();
    let master = machine.git.tip("master").unwrap();
    machine.git.set_not_ancestor(&selected, &master);
    let key = the_check(platform).key;
    let (server, tips) = machine.daemon();
    machine.switch.set(Some(server.clone()));
    server.start_internal(
        tips.verb.clone(),
        TipRoundVerb::request(&target, Seq(0), &ctx.repo),
    );
    assert!(until(|| machine.commands.begun() == 1));
    machine.landing.blocked.store(true, Ordering::SeqCst);
    machine.commands.finish_all();
    assert!(until(|| machine.landing.waited.load(Ordering::SeqCst)));
    assert!(lock(&machine.landing.owner).is_none());
    assert_eq!(machine.commands.begun(), 1);

    let passing_key = record_repair(&machine, &target, &repair, &key, evidence);
    if evidence == Evidence::OutsideCandidate {
        machine.git.set_not_ancestor(&repair, &selected);
    }
    machine.git.set_tip("staging", selected.clone());
    assert!(
        machine
            .hub
            .update_tip_candidate(&TipCandidateUpdate {
                superseding: false,
                expected: machine.hub.tip_candidate().unwrap(),
                replacement: TipCandidate::staging(selected.clone()),
            })
            .unwrap()
    );
    let checking = turn_on_a_thread(tips.poll_every(Duration::from_millis(5)), ctx.clone());
    if evidence == Evidence::Complete {
        assert!(until(|| checking.is_finished()));
        let (tips, turn) = checking.join().unwrap();
        assert_eq!(
            turn.unwrap(),
            Some((
                target,
                TipOutcome::Superseded {
                    by: selected.clone()
                }
            ))
        );
        assert!(lock(&machine.landing.owner).is_none());
        assert_eq!(machine.commands.begun(), 1);

        machine.landing.blocked.store(false, Ordering::SeqCst);
        let checking = turn_on_a_thread(tips, ctx);
        assert!(until(|| machine.commands.begun() == 2));
        let updated = machine.threads.work.check_at(&selected, &key.check).key;
        assert_ne!(updated.hash, key.hash);
        assert_ne!(updated.hash, passing_key.hash);
        assert!(
            machine
                .hub
                .tip_claims()
                .iter()
                .any(|claim| claim.commit == selected)
        );
        machine.commands.finish_all();
        let (_, turn) = checking.join().unwrap();
        assert_eq!(turn.unwrap(), Some((selected, TipOutcome::Verified)));
        assert!(lock(&machine.landing.owner).is_none());
    } else {
        // A second evidence query proves the first returned without ending the old round.
        assert!(until(|| machine.hub.regression_repair_queries().len() >= 2));
        if evidence == Evidence::AnotherFailure {
            assert_eq!(machine.hub.regression_repair_queries()[0].checks.len(), 2);
        }
        machine.landing.blocked.store(false, Ordering::SeqCst);
        assert!(until(|| {
            machine.commands.finish_all();
            checking.is_finished()
        }));
        let (_, turn) = checking.join().unwrap();
        assert!(matches!(
            turn.unwrap(),
            Some((tip, TipOutcome::Failed { .. })) if tip == target
        ));
    }
}

fn record_repair(
    machine: &TipMachine,
    target: &Commit,
    repair: &Commit,
    failed: &ResultKey,
    evidence: Evidence,
) -> ResultKey {
    let ctx = &machine.threads.ctx;
    let passed = ResultKey {
        hash: InputHash::new("d".repeat(64)).unwrap(),
        ..failed.clone()
    };
    let repair_passes = if evidence == Evidence::Missing {
        Vec::new()
    } else {
        ctx.hub
            .store(&[NewResult {
                key: passed.clone(),
                outcome: Outcome::Pass,
                machine: ctx.machine.clone(),
                record: RecordId(1),
                output: None,
                cost: ResultCost::default(),
                areas: Vec::new(),
                stage: None,
            }])
            .unwrap();
        vec![passed.clone()]
    };
    let first_bad: Commit = "ababa00".parse().unwrap();
    let gated_base: Commit = "abababa".parse().unwrap();
    if evidence == Evidence::GateBeforeFailure {
        machine.git.set_not_ancestor(&first_bad, &gated_base);
    }
    machine
        .hub
        .landed(&Landed {
            ticket: "t.1".parse().unwrap(),
            machine: ctx.machine.clone(),
            session: "repair".parse().unwrap(),
            work: LandedWork {
                commits: vec![repair.clone()],
                gated_base: Some(gated_base),
                repair_passes,
                ..LandedWork::default()
            },
            fresh: false,
            pressure: None,
            defer_successor: false,
            test_only_files: Vec::new(),
            harness_files: Vec::new(),
            switch_on: Vec::new(),
            retire: Vec::new(),
            still_failing: Vec::new(),
            release: None,
        })
        .unwrap();
    let landed = machine.hub.landings().pop().unwrap();
    machine.hub.set_regression_repairs(
        target.clone(),
        landed
            .work
            .repair_passes
            .iter()
            .map(|_| RegressionRepair {
                failed: failed.clone(),
                first_bad: first_bad.clone(),
                landing: repair.clone(),
                gated_base: landed.work.gated_base.clone(),
            })
            .collect(),
    );
    passed
}

#[test]
fn a_passing_repair_releases_a_round_waiting_for_a_tree_and_the_selected_tip_runs() {
    old_round_with_repair(Evidence::Complete);
}

#[test]
fn a_round_waiting_for_a_tree_keeps_searching_without_a_passing_repair() {
    old_round_with_repair(Evidence::Missing);
}

#[test]
fn a_round_waiting_for_a_tree_keeps_searching_if_the_repair_is_outside_the_candidate() {
    old_round_with_repair(Evidence::OutsideCandidate);
}

#[test]
fn a_round_waiting_for_a_tree_keeps_searching_if_the_gate_base_lacks_the_regression() {
    old_round_with_repair(Evidence::GateBeforeFailure);
}

#[test]
fn a_round_waiting_for_a_tree_keeps_searching_if_a_second_failure_is_unresolved() {
    old_round_with_repair(Evidence::AnotherFailure);
}
