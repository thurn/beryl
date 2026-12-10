use ignite_core::protocol::hub::{
    CheckFix, FixOutcome, FixSource, FlakyReport, FoundBy, RegressionReport,
};
use ignite_core::protocol::tickets::{BatchRequest, Operation};
use ignite_store::hub::{batch, checks, findings, fix_outcomes};

use super::tests::{at, claim, file, landed, open, post, post_with_test_paths, register, start};
use super::{Connection, Request, Timestamp, json};
use crate::upkeep::{Upkeep, filing::UPKEEP, regressions};

fn report(name: &str) -> RegressionReport {
    RegressionReport {
        check: format!("unit:{name}").parse().unwrap(),
        first_bad: "badd".parse().unwrap(),
        last_good: "600d".parse().unwrap(),
        caused_by: None,
        output: "failed".to_owned(),
        suspects: Vec::new(),
        platform: None,
        search: None,
        found_by: FoundBy::TipVerification,
        detected_at: None,
    }
}

fn history(conn: &mut Connection, query: (&str, &str), now: Timestamp) -> Vec<CheckFix> {
    let request = Request {
        method: "GET".to_owned(),
        path: "/checks/fix-outcomes".to_owned(),
        query: vec![(query.0.to_owned(), query.1.to_owned())],
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let reply = crate::routes::checks::handle(conn, &request, now).unwrap();
    assert_eq!(reply.status, 200);
    serde_json::from_slice(&reply.body).unwrap()
}

#[test]
fn closing_regressions_records_every_check_and_each_close_once() {
    let mut conn = open();
    register(&mut conn);
    let config = ["**/tests/**".to_owned(), "**/*_tests.rs".to_owned()];
    for (index, (files, outcome)) in [
        (
            vec!["src/main.rs", "tests/regression.rs"],
            FixOutcome::Product,
        ),
        (
            vec!["tests/regression.rs", "src/read_tests.rs"],
            FixOutcome::TestOnly,
        ),
        (vec![], FixOutcome::None),
    ]
    .into_iter()
    .enumerate()
    {
        let a = report(&format!("a{index}"));
        let b = report(&format!("b{index}"));
        let (ticket, _) = regressions::file(&mut conn, UPKEEP, &a, at(1.0)).unwrap();
        let (grouped, _) = regressions::file(&mut conn, UPKEEP, &b, at(1.0)).unwrap();
        assert_eq!(ticket, grouped);
        assert_eq!(
            post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
            200
        );
        let mut body = landed(&ticket, "a", "fixed");
        body["work"]["files"] = json!(files);
        if files.is_empty() {
            body["work"]["commits"] = json!([]);
        }
        assert_eq!(
            post_with_test_paths(&mut conn, "/landed", &body, at(3.0), &config).0,
            200
        );
        assert_eq!(
            post_with_test_paths(&mut conn, "/landed", &body, at(4.0), &config).0,
            200
        );
        for check in [&a.check, &b.check] {
            let fixes = history(&mut conn, ("check", check.as_str()), at(4.0));
            assert_eq!(
                fixes,
                vec![CheckFix {
                    check: check.clone(),
                    ticket: ticket.parse().unwrap(),
                    at: at(3.0),
                    outcome,
                    source: FixSource::Regression,
                    first_bad: Some(a.first_bad.clone()),
                    fixing_commit: (!files.is_empty()).then(|| "3a9e4c1".parse().unwrap()),
                }]
            );
        }

        if outcome == FixOutcome::Product {
            let (reopened, change) = regressions::file(&mut conn, UPKEEP, &a, at(5.0)).unwrap();
            assert_eq!(ticket, reopened);
            assert_eq!(change, regressions::Outcome::Reopened);
            assert_eq!(
                post(&mut conn, "/claims", &claim(&ticket, "b"), at(6.0)).0,
                200
            );
            let close = json!({"ticket": ticket, "machine": "m-1", "session": "b", "reason": "already fixed"});
            assert_eq!(post(&mut conn, "/close", &close, at(7.0)).0, 200);
            let fixes = history(&mut conn, ("check", a.check.as_str()), at(8.0));
            assert_eq!(fixes.len(), 2);
            assert_eq!(fixes[0].outcome, FixOutcome::None);
            assert_eq!(fixes[0].fixing_commit, None);
            assert_eq!(fixes[1].outcome, FixOutcome::Product);
            let cutoff = at(8.0).plus_seconds(fix_outcomes::HISTORY_DAYS * 86_400.0);
            assert!(history(&mut conn, ("check", a.check.as_str()), cutoff).is_empty());
        }
    }
    let now = at(8.0).plus_seconds(fix_outcomes::HISTORY_DAYS * 86_400.0);
    let products = history(&mut conn, ("outcome", "product"), now);
    let checks: Vec<_> = products.iter().map(|fix| fix.check.as_str()).collect();
    assert_eq!(checks, ["unit:a0", "unit:b0"]);
    assert!(
        products
            .iter()
            .all(|fix| fix.outcome == FixOutcome::Product)
    );
}

#[test]
fn a_fix_touching_harness_files_and_no_product_files_is_a_harness_fix() {
    let mut conn = open();
    register(&mut conn);
    let config = ["**/tests/**".to_owned()];
    let a = report("harness");
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &a, at(1.0)).unwrap();
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
        200
    );
    let mut body = landed(&ticket, "a", "fixed");
    body["work"]["files"] = json!(["tools/oracles/Harness.java", "tests/regression.rs"]);
    body["harness_files"] = json!(["tools/oracles/Harness.java"]);
    assert_eq!(
        post_with_test_paths(&mut conn, "/landed", &body, at(3.0), &config).0,
        200
    );
    let fixes = history(&mut conn, ("check", a.check.as_str()), at(4.0));
    assert_eq!(fixes[0].outcome, FixOutcome::Harness);
    let now = at(4.0).plus_seconds(fix_outcomes::HISTORY_DAYS * 86_400.0);
    assert!(history(&mut conn, ("outcome", "product"), now).is_empty());
}

#[test]
fn closing_a_flaky_ticket_by_batch_records_each_grouped_check_once() {
    let mut conn = open();
    for check in ["unit:a", "unit:b"] {
        checks::register(&conn, check).unwrap();
        for commit in ["aaaa", "bbbb"] {
            let report = FlakyReport {
                check: check.parse().unwrap(),
                hash: "a".repeat(64).parse().unwrap(),
                commit: commit.parse().unwrap(),
                machine: "m-1".parse().unwrap(),
                always: true,
                command: format!("m-1:{commit}"),
                output: "flaked".to_owned(),
                interrupted: false,
                failed_in_command: 0,
            };
            checks::record_flaky(&conn, &report, start()).unwrap();
        }
    }
    let outcome = Upkeep::new(None).unwrap().pass(&mut conn, at(1.0)).unwrap();
    assert_eq!(outcome.tickets_filed.len(), 2);
    let ticket = &outcome.tickets_filed[0];
    assert_eq!(ticket, &outcome.tickets_filed[1]);
    let request = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Close {
            id: ticket.clone(),
            reason: "cleared".into(),
            include_ready: false,
        }],
    };
    batch::apply(&mut conn, &request, "operator", "m-1", at(2.0)).unwrap();
    let fixes = fix_outcomes::between(&conn, start(), at(3.0), None).unwrap();
    assert_eq!(fixes.len(), 2);
    for (fix, check) in fixes.iter().zip(["unit:a", "unit:b"]) {
        assert_eq!(fix.check.as_str(), check);
        assert_eq!(fix.ticket.as_str(), ticket);
        assert_eq!(fix.source, FixSource::Flaky);
        assert_eq!(fix.outcome, FixOutcome::None);
    }
}

#[test]
fn an_ordinary_batch_records_outcomes_only_on_the_repair_ticket() {
    let mut conn = open();
    register(&mut conn);
    for check in ["unit:fixed", "unit:unresolved"] {
        let report = FlakyReport {
            check: check.parse().unwrap(),
            hash: "a".repeat(64).parse().unwrap(),
            commit: "aaaa".parse().unwrap(),
            machine: "m-1".parse().unwrap(),
            always: false,
            command: "m-1:run-1".to_owned(),
            output: "flaked".to_owned(),
            interrupted: false,
            failed_in_command: 0,
        };
        checks::register(&conn, check).unwrap();
        checks::record_flaky(&conn, &report, start()).unwrap();
    }
    let pass = Upkeep::new(None).unwrap().pass(&mut conn, at(1.0)).unwrap();
    let [triage] = pass.tickets_filed.try_into().expect("one pending batch");
    let request = serde_json::from_value(json!({"ops": [
        {"op":"create","fields":{"title":"Fix the isolated cause","labels":["flaky"],
                                "metadata":{"ignite_checks":["unit:fixed"]}}},
        {"op":"close","id":triage,"reason":"Filed one repair; other evidence unresolved"}
    ]}))
    .unwrap();
    let batch::BatchOutcome::Applied(reply) =
        batch::apply(&mut conn, &request, "test", "m-1", at(2.0)).unwrap()
    else {
        panic!("triage did not close");
    };
    assert!(
        fix_outcomes::between(&conn, start(), at(3.0), None)
            .unwrap()
            .is_empty()
    );
    let repair = reply.results[0].id.as_str();
    assert_eq!(
        post(&mut conn, "/claims", &claim(repair, "a"), at(3.0)).0,
        200
    );
    assert_eq!(
        post(&mut conn, "/landed", &landed(repair, "a", "fixed"), at(4.0)).0,
        200
    );
    let [fix]: [CheckFix; 1] = fix_outcomes::between(&conn, start(), at(5.0), None)
        .unwrap()
        .try_into()
        .expect("one repaired check");
    assert_eq!(fix.check.as_str(), "unit:fixed");
    assert_eq!(fix.ticket.as_str(), repair);
    assert_eq!(fix.outcome, FixOutcome::Product);
    assert_eq!(
        ignite_store::hub::check_state::flaky_ticket(&conn, "unit:unresolved").unwrap(),
        Some(triage)
    );
}

#[test]
fn only_product_landings_credit_exploration() {
    let mut conn = open();
    register(&mut conn);
    let ids = file(
        &mut conn,
        &[
            ("first", &["found-by:fuzz"], &[]),
            ("second", &["found-by:fuzz"], &[]),
        ],
    );
    let config = ["**/tests/**".to_owned()];
    for (id, file) in ids.iter().zip(["tests/regression.rs", "src/main.rs"]) {
        assert_eq!(
            post(&mut conn, "/claims", &claim(id.as_str(), "a"), at(1.0)).0,
            200
        );
        let mut body = landed(id.as_str(), "a", "fixed");
        body["work"]["files"] = json!([file]);
        assert_eq!(
            post_with_test_paths(&mut conn, "/landed", &body, at(2.0), &config).0,
            200
        );
    }
    let days = findings::exploration_since(&conn, &start().day()).unwrap();
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].family, "fuzz");
    assert_eq!(days[0].bugs, 1);
}

#[test]
fn a_test_only_close_follows_up_each_registered_check_and_leaves_protected_checks_on() {
    use ignite_core::config::Rules;
    use ignite_core::protocol::hub::CheckState;
    use ignite_store::hub::{check_state, tickets};

    let mut conn = open();
    register(&mut conn);
    let names = ["ordinary", "protected", "unknown"];
    for name in &names[..2] {
        checks::register(&conn, &format!("unit:{name}")).unwrap();
    }
    // One test-only close is not enough, so each check already had an acknowledged one.
    for (seq, name) in names.iter().enumerate() {
        conn.execute(
            "INSERT INTO check_fix_outcomes
                (close_seq, check_name, ticket, at, outcome, source, first_bad, fixing_commit)
             VALUES (?1, ?2, 'EARLY', ?3, 'test-only', 'regression', 'e4r1y', 'f1x0')",
            rusqlite::params![
                -(seq as i64) - 1,
                format!("unit:{name}"),
                at(0.5).to_string()
            ],
        )
        .unwrap();
    }
    let mut regression_ticket = None;
    for name in names {
        let mut report = report(name);
        report.output = format!("{name} failed with a brittle assertion");
        let (ticket, _) = regressions::file(&mut conn, UPKEEP, &report, at(1.0)).unwrap();
        assert_eq!(regression_ticket.get_or_insert(ticket.clone()), &ticket);
    }
    let regression_ticket = regression_ticket.unwrap();
    assert_eq!(
        post(
            &mut conn,
            "/claims",
            &claim(&regression_ticket, "a"),
            at(2.0)
        )
        .0,
        200
    );
    let mut body = landed(&regression_ticket, "a", "fixed");
    body["work"]["files"] = json!(["tests/regression.rs"]);
    assert_eq!(
        post_with_test_paths(
            &mut conn,
            "/landed",
            &body,
            at(3.0),
            &["tests/**".to_owned()]
        )
        .0,
        200
    );

    let mut upkeep = Upkeep::new(None).unwrap().with_rules(Rules {
        protected: vec!["unit:protected".to_owned()],
        ..Rules::default()
    });
    let result = upkeep.pass(&mut conn, at(4.0)).unwrap();
    assert_eq!(result.checks_switched_off, ["unit:ordinary"]);
    assert_eq!(result.tickets_filed.len(), 2);
    let remedy = &result.tickets_filed[0];
    assert_eq!(&result.tickets_filed[1], remedy);
    let ordinary = tickets::load(&conn, remedy).unwrap().unwrap();
    assert!(
        ordinary
            .body
            .contains("ordinary failed with a brittle assertion")
    );
    assert!(ordinary.body.contains("Fixing commit 3a9e4c1"));
    assert!(
        ordinary
            .body
            .contains("previous test-only close was regression EARLY")
    );
    assert!(
        ordinary
            .body
            .contains("Delete unit:ordinary or redesign it")
    );
    let comments = tickets::comments(&conn, remedy).unwrap();
    assert_eq!(comments.len(), 1);
    assert!(
        comments[0]
            .text
            .contains("protected failed with a brittle assertion")
    );
    assert!(
        comments[0]
            .text
            .contains("It stays on because it is protected.")
    );
    assert_eq!(
        check_state::state(&conn, "unit:protected").unwrap(),
        Some(CheckState::On)
    );
    assert_eq!(check_state::state(&conn, "unit:unknown").unwrap(), None);
    assert_eq!(
        check_state::flaky_ticket(&conn, "unit:ordinary").unwrap(),
        Some(remedy.clone())
    );

    checks::set_state(&conn, "unit:ordinary", CheckState::On).unwrap();
    let result = upkeep.pass(&mut conn, at(5.0)).unwrap();
    assert!(result.tickets_filed.is_empty());
    assert!(result.checks_switched_off.is_empty());
    assert_eq!(
        check_state::state(&conn, "unit:ordinary").unwrap(),
        Some(CheckState::On)
    );
}

#[test]
fn the_culprit_tickets_own_test_update_and_scenario_changes_do_not_switch_checks_off() {
    use ignite_core::protocol::hub::CheckState;
    use ignite_store::hub::check_state;

    let mut conn = open();
    register(&mut conn);
    for (name, path) in [
        ("own-update", "tests/regression.rs"),
        ("scenario", "src/rules/scenarios.rs"),
    ] {
        let mut report = report(name);
        checks::register(&conn, report.check.as_str()).unwrap();
        let (ticket, _) = regressions::file(&mut conn, UPKEEP, &report, at(1.0)).unwrap();
        if name == "own-update" {
            report.caused_by = Some(ticket.parse().unwrap());
            regressions::file(&mut conn, UPKEEP, &report, at(1.0)).unwrap();
        }
        assert_eq!(
            post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
            200
        );
        let mut body = landed(&ticket, "a", "fixed");
        body["work"]["files"] = json!([path]);
        assert_eq!(
            post_with_test_paths(
                &mut conn,
                "/landed",
                &body,
                at(3.0),
                &["tests/**".to_owned()]
            )
            .0,
            200
        );
        let result = Upkeep::new(None).unwrap().pass(&mut conn, at(4.0)).unwrap();
        assert!(result.tickets_filed.is_empty());
        assert!(result.checks_switched_off.is_empty());
        assert_eq!(
            check_state::state(&conn, report.check.as_str()).unwrap(),
            Some(CheckState::On)
        );
    }
}

#[test]
fn inline_test_only_edits_in_product_files_classify_as_test_only() {
    let mut conn = open();
    register(&mut conn);
    let config = ["**/tests.rs".to_owned()];

    let test_only = report("cfg-test");
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &test_only, at(1.0)).unwrap();
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
        200
    );
    let mut body = landed(&ticket, "a", "updated inline unit test");
    body["work"]["files"] = json!(["src/rule_changes.rs", "src/trackers/tests.rs"]);
    body["test_only_files"] = json!(["src/rule_changes.rs"]);
    assert_eq!(
        post_with_test_paths(&mut conn, "/landed", &body, at(3.0), &config).0,
        200
    );
    let fixes = history(&mut conn, ("check", test_only.check.as_str()), at(4.0));
    assert_eq!(fixes.len(), 1);
    assert_eq!(fixes[0].outcome, FixOutcome::TestOnly);

    let mixed = report("mixed");
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &mixed, at(5.0)).unwrap();
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "b"), at(6.0)).0,
        200
    );
    let mut body = landed(&ticket, "b", "fixed production code and inline test");
    body["work"]["files"] = json!(["src/rule_changes.rs", "src/other.rs"]);
    body["test_only_files"] = json!(["src/rule_changes.rs"]);
    assert_eq!(
        post_with_test_paths(&mut conn, "/landed", &body, at(7.0), &config).0,
        200
    );
    let fixes = history(&mut conn, ("check", mixed.check.as_str()), at(8.0));
    assert_eq!(fixes.len(), 1);
    assert_eq!(fixes[0].outcome, FixOutcome::Product);
}

#[test]
fn reopening_a_regression_ticket_does_not_restamp_already_fixed_checks() {
    let mut conn = open();
    register(&mut conn);
    let config = ["**/tests/**".to_owned()];

    let first = report("first");
    let second = report("second");
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &first, at(1.0)).unwrap();
    let (grouped, _) = regressions::file(&mut conn, UPKEEP, &second, at(1.0)).unwrap();
    assert_eq!(ticket, grouped);
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
        200
    );
    let mut body = landed(&ticket, "a", "test-only fix");
    body["work"]["files"] = json!(["tests/first.rs"]);
    assert_eq!(
        post_with_test_paths(&mut conn, "/landed", &body, at(3.0), &config).0,
        200
    );

    // Both checks pass at a verified tip and are marked fixed.
    ignite_store::hub::tips::regression_fixed(&conn, first.check.as_str()).unwrap();
    ignite_store::hub::tips::regression_fixed(&conn, second.check.as_str()).unwrap();

    // Only `first` fails again and reopens the ticket; its fix touches a product file.
    let (reopened, change) = regressions::file(&mut conn, UPKEEP, &first, at(5.0)).unwrap();
    assert_eq!(reopened, ticket);
    assert_eq!(change, regressions::Outcome::Reopened);
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "b"), at(6.0)).0,
        200
    );
    let mut body = landed(&ticket, "b", "product fix");
    body["work"]["files"] = json!(["src/lib.rs"]);
    assert_eq!(
        post_with_test_paths(&mut conn, "/landed", &body, at(7.0), &config).0,
        200
    );

    let first_fixes = history(&mut conn, ("check", first.check.as_str()), at(8.0));
    assert_eq!(first_fixes.len(), 2);
    assert_eq!(first_fixes[0].outcome, FixOutcome::Product);
    assert_eq!(first_fixes[1].outcome, FixOutcome::TestOnly);

    let second_fixes = history(&mut conn, ("check", second.check.as_str()), at(8.0));
    assert_eq!(
        second_fixes.len(),
        1,
        "already-fixed check must not be stamped again on reopen close"
    );
    assert_eq!(second_fixes[0].outcome, FixOutcome::TestOnly);
}

/// Lands a fix for a regression while `stale` is the candidate, after a round has seen the
/// regression's check fail at `stale` when `failed` is set, and returns the candidate after.
fn candidate_after_fix(
    failed: bool,
) -> (
    ignite_core::tipround::TipCandidate,
    ignite_core::tipround::TipCandidate,
) {
    use ignite_core::ids::{Commit, InputHash};
    use ignite_core::protocol::hub::{ResultKey, TipCheckFailures};
    use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};
    use ignite_store::hub::tips;

    let mut conn = open();
    register(&mut conn);
    let stale = TipCandidate {
        commit: Commit::new("aaaaaaa").unwrap(),
        retry_on_new_tip: false,
        fallback: None,
    };
    assert!(
        tips::update_candidate(
            &mut conn,
            &TipCandidateUpdate {
                superseding: false,
                expected: None,
                replacement: stale.clone(),
            },
            at(0.5),
        )
        .unwrap()
    );

    let first = report("first");
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &first, at(1.0)).unwrap();
    if failed {
        // The regression has an open ticket, so this failure alone keeps the candidate.
        let failures = TipCheckFailures {
            commit: stale.commit.clone(),
            checks: vec![ResultKey {
                check: first.check.clone(),
                hash: InputHash::new("a".repeat(64)).unwrap(),
                platform: None,
            }],
        };
        tips::note_check_failures(&mut conn, &failures).unwrap();
        assert!(!tips::candidate(&conn).unwrap().unwrap().retry_on_new_tip);
    }
    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "a"), at(2.0)).0,
        200
    );
    assert_eq!(
        post(
            &mut conn,
            "/landed",
            &landed(&ticket, "a", "fixed"),
            at(3.0)
        )
        .0,
        200
    );
    (stale, tips::candidate(&conn).unwrap().unwrap())
}

#[test]
fn landing_a_regression_or_justiciar_fix_lets_tip_verification_advance_past_stale_candidate() {
    let (stale, updated) = candidate_after_fix(true);
    assert_eq!(updated.commit, stale.commit);
    assert!(updated.retry_on_new_tip);
}

#[test]
fn landing_a_fix_keeps_a_candidate_no_round_has_seen_fail() {
    let (stale, updated) = candidate_after_fix(false);
    assert_eq!(updated, stale);
}

#[test]
fn repair_evidence_requires_a_recorded_failure_and_a_same_platform_pass_on_its_landing() {
    use ignite_core::config::Os;
    use ignite_core::protocol::hub::{
        RegressionRepair, ResultKey, TipCheckFailures, TipFailure, TipState, TipVerified,
    };
    use ignite_store::hub::tips;

    let mut conn = open();
    register(&mut conn);
    let mut report = report("repair");
    report.platform = Some(Os::Macos);
    let (ticket, _) = regressions::file(&mut conn, UPKEEP, &report, at(1.0)).unwrap();
    let old: ResultKey = ResultKey {
        check: report.check.clone(),
        hash: "a".repeat(64).parse().unwrap(),
        platform: report.platform,
    };
    let wrong_platform = ResultKey {
        platform: Some(Os::Windows),
        ..old.clone()
    };
    let wrong_hash = ResultKey {
        hash: "b".repeat(64).parse().unwrap(),
        ..old.clone()
    };
    let tip = "bbbb".parse().unwrap();
    tips::verified(
        &conn,
        &TipVerified {
            commit: tip,
            machine: "m-1".parse().unwrap(),
            state: TipState::Failed,
            failure: Some(TipFailure {
                checks: vec![old.clone(), wrong_platform.clone()],
                unverified_commits: Vec::new(),
            }),
            regression_passes: None,
            regression_absences: None,
            failed_descendant: None,
        },
        at(2.0),
    )
    .unwrap();
    let mut ask = TipCheckFailures {
        commit: "bbbb".parse().unwrap(),
        checks: vec![old.clone(), wrong_platform, wrong_hash.clone()],
    };
    let query = |conn: &mut Connection, ask: &TipCheckFailures| -> Vec<RegressionRepair> {
        let request = Request {
            method: "POST".into(),
            path: "/regressions/repairs".into(),
            query: Vec::new(),
            writer: None,
            body: serde_json::to_vec(ask).unwrap(),
            headers: Vec::new(),
        };
        let reply = crate::routes::checks::handle(conn, &request, at(5.0)).unwrap();
        assert_eq!(reply.status, 200);
        serde_json::from_slice(&reply.body).unwrap()
    };
    assert!(query(&mut conn, &ask).is_empty());

    assert_eq!(
        post(&mut conn, "/claims", &claim(&ticket, "a"), at(3.0)).0,
        200
    );
    let mut body = landed(&ticket, "a", "fixed");
    body["work"]["gated_base"] = json!("abcd");
    body["work"]["repair_passes"] = json!([wrong_hash]);
    assert_eq!(post(&mut conn, "/landed", &body, at(4.0)).0, 200);
    assert_eq!(
        query(&mut conn, &ask),
        vec![RegressionRepair {
            failed: old,
            first_bad: report.first_bad,
            landing: "3a9e4c1".parse().unwrap(),
            gated_base: Some("abcd".parse().unwrap()),
        }]
    );
    ask.commit = "cccc".parse().unwrap();
    assert!(query(&mut conn, &ask).is_empty());
}
