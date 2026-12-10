use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::ResultCost;
use ignite_core::protocol::hub::{
    BaselineFailure, BaselineResolution, NewResult, TipCheckFailures,
};
use ignite_store::hub::{results, tickets, tips};
use rusqlite::{Connection, params};

use super::support::*;

fn setup(name: &str) -> (Hubs, Tokens, BaselineFailure) {
    let hubs = Hubs::start(name);
    let checkout = hubs.dir.join("checkout");
    git(&checkout, &["push", "--quiet", "origin", "HEAD:staging"]);
    let report = BaselineFailure {
        baseline: git(&checkout, &["rev-parse", "HEAD"])
            .trim()
            .parse()
            .unwrap(),
        key: ignite_core::protocol::hub::ResultKey {
            check: "unit:failure".parse().unwrap(),
            platform: Some(ignite_core::config::Os::Linux),
            hash: "a".repeat(64).parse().unwrap(),
        },
        candidate_hash: "b".repeat(64).parse().unwrap(),
    };
    let ticket = hubs.create("Cloud landing", None);
    let tokens = hubs.session(&ticket);
    let work = Some(tokens.work.as_str());
    let pending = hubs.cloud(
        "POST",
        "/baseline-failure",
        work,
        &serde_json::to_vec(&report).unwrap(),
    );
    assert_eq!(pending.status, 409, "{}", pending.text());
    let claim = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claim.status, 200, "{}", claim.text());
    (hubs, tokens, report)
}

fn send_report(hubs: &Hubs, tokens: &Tokens, report: &BaselineFailure) -> BaselineResolution {
    let reply = hubs.cloud(
        "POST",
        "/baseline-failure",
        Some(&tokens.work),
        &serde_json::to_vec(report).unwrap(),
    );
    assert_eq!(reply.status, 200, "{}", reply.text());
    serde_json::from_slice(&reply.body).unwrap()
}

fn store_result(
    conn: &mut Connection,
    report: &BaselineFailure,
    verification: &str,
    commit: &str,
    outcome: Outcome,
) {
    conn.execute(
        "INSERT INTO records (machine, ticket, verb, class, family, queued_s, wall_s,
                              cpu_s, peak_mb, commit_sha, ignite, at)
         VALUES ('m-1', ?1, 'test', 'agent', 'unit', 0, 0, 0, 0, ?2, 'v', ?3)",
        params![verification, commit, now().to_string()],
    )
    .unwrap();
    results::store(
        conn,
        &[NewResult {
            key: report.key.clone(),
            outcome,
            machine: "m-1".parse().unwrap(),
            record: ignite_core::ids::RecordId(conn.last_insert_rowid().try_into().unwrap()),
            output: None,
            cost: ResultCost::default(),
            areas: Vec::new(),
            stage: None,
        }],
        now(),
    )
    .unwrap();
}

#[test]
fn a_cloud_baseline_needs_fleet_evidence_and_reuses_one_verification_and_repair() {
    let (hubs, tokens, mut report) = setup("baseline");
    let body = serde_json::to_vec(&report).unwrap();
    for token in [None, Some(tokens.report.as_str())] {
        assert_eq!(
            hubs.cloud("POST", "/baseline-failure", token, &body).status,
            401
        );
    }
    assert_eq!(
        hubs.cloud("POST", "/regressions/landing", Some(&tokens.work), &body)
            .status,
        404
    );

    let requested = send_report(&hubs, &tokens, &report);
    let BaselineResolution::Verification { ticket } = &requested else {
        panic!("expected a verification ticket, got {requested:?}");
    };
    let mut conn = hubs.db();
    let verification = tickets::load(&conn, ticket.as_str()).unwrap().unwrap();
    assert!(
        verification
            .labels
            .iter()
            .any(|label| label == "needs:fleet")
    );
    assert_eq!(verification.needs_os, report.key.platform);
    assert_eq!(
        verification.metadata["baseline_verification"],
        serde_json::to_value(&report).unwrap()
    );
    report.candidate_hash = "c".repeat(64).parse().unwrap();
    assert_eq!(send_report(&hubs, &tokens, &report), requested);

    store_result(&mut conn, &report, ticket.as_str(), "abcd", Outcome::Fail);
    assert_eq!(send_report(&hubs, &tokens, &report), requested);
    assert!(tips::open_regressions(&conn).unwrap().is_empty());

    store_result(
        &mut conn,
        &report,
        ticket.as_str(),
        report.baseline.as_str(),
        Outcome::Fail,
    );
    let confirmed = send_report(&hubs, &tokens, &report);
    let BaselineResolution::Repair { ticket: repair } = &confirmed else {
        panic!("expected a repair ticket, got {confirmed:?}");
    };
    assert_eq!(send_report(&hubs, &tokens, &report), confirmed);
    assert_eq!(
        tips::open_regressions(&conn).unwrap(),
        vec![(report.key.check.to_string(), repair.to_string())]
    );

    let checkout = hubs.dir.join("checkout");
    git(
        &checkout,
        &[
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "advance staging",
        ],
    );
    git(&checkout, &["push", "--quiet", "origin", "HEAD:staging"]);
    let tip = git(&checkout, &["rev-parse", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    assert_eq!(
        send_report(&hubs, &tokens, &report),
        BaselineResolution::Moved { tip }
    );
    assert_eq!(tips::open_regressions(&conn).unwrap().len(), 1);
}

#[test]
fn a_fleet_pass_of_the_exact_baseline_keeps_the_failed_cloud_gate_blocked() {
    let (hubs, tokens, report) = setup("baseline-pass");
    let BaselineResolution::Verification { ticket } = send_report(&hubs, &tokens, &report) else {
        panic!("expected a verification ticket");
    };
    let mut conn = hubs.db();
    store_result(
        &mut conn,
        &report,
        ticket.as_str(),
        report.baseline.as_str(),
        Outcome::Pass,
    );
    assert_eq!(
        send_report(&hubs, &tokens, &report),
        BaselineResolution::Passed
    );
    assert!(tips::open_regressions(&conn).unwrap().is_empty());
}

#[test]
fn a_trusted_tip_observation_corroborates_only_the_exact_platform_and_input_hash() {
    let (hubs, tokens, report) = setup("baseline-tip-evidence");
    let mut conn = hubs.db();
    tips::seen(&conn, report.baseline.as_str(), now()).unwrap();
    tips::note_check_failures(
        &mut conn,
        &TipCheckFailures {
            commit: report.baseline.clone(),
            checks: vec![report.key.clone()],
        },
    )
    .unwrap();

    let mut different_key = report.clone();
    different_key.key.platform = None;
    assert!(matches!(
        send_report(&hubs, &tokens, &different_key),
        BaselineResolution::Verification { .. }
    ));
    different_key.key = report.key.clone();
    different_key.key.hash = "d".repeat(64).parse().unwrap();
    assert!(matches!(
        send_report(&hubs, &tokens, &different_key),
        BaselineResolution::Verification { .. }
    ));
    assert!(tips::open_regressions(&conn).unwrap().is_empty());
    assert!(matches!(
        send_report(&hubs, &tokens, &report),
        BaselineResolution::Repair { .. }
    ));
}
