use super::*;
use ignite_core::protocol::cloud::MAX_GATE_EVIDENCE_BYTES;

#[test]
fn a_gate_failure_is_visible_on_its_ticket_after_work_ends() {
    let hubs = Hubs::start("gate-failure");
    let id = hubs.create("Cloud work", None);
    let other = hubs.create("Other work", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let report = Some(tokens.report.as_str());
    let body = json!({
        "handle": "L-33",
        "verb": "land",
        "exit": { "signal": 9 },
        "stage": format!("running the integration checks with {}", tokens.work),
        "error": format!("cleanup left a report for {}", tokens.report),
        "ticket": other,
    });
    let send_failure = |token, body: &Value| {
        hubs.cloud("POST", "/gate-failure", token, body.to_string().as_bytes())
    };
    assert_eq!(send_failure(work, &body).status, 401);

    let mut invalid = body.clone();
    invalid["error"] = json!("x".repeat(MAX_GATE_EVIDENCE_BYTES + 1));
    assert_eq!(send_failure(report, &invalid).status, 400);
    invalid = body.clone();
    invalid["verb"] = json!("test");
    assert_eq!(send_failure(report, &invalid).status, 400);

    // Passing check records say nothing about whether the gate wrote a verdict.
    let records = json!({ "records": [{
        "machine": "m-1", "verb": "check", "class": "land", "family": "integration", "queued_s": 0.0,
        "wall_s": 1.0, "cpu_s": 1.0, "instructions": null, "peak_mb": 1, "outcome": "pass",
        "commit": null, "ignite": "abc", "at": "2026-12-02T20:00:00.000Z",
    }]});
    let rows = hubs.cloud("POST", "/records", work, records.to_string().as_bytes());
    assert_eq!(rows.status, 200, "{}", rows.text());

    hubs.batch(&json!([{"op": "close", "id": id, "reason": "closed"}]));
    let result = send_failure(report, &body);
    assert_eq!(result.status, 200, "{}", result.text());
    assert_eq!(
        send_failure(report, &body).status,
        200,
        "retry the same handle"
    );
    let comments = ignite_store::hub::tickets::comments(&hubs.db(), &id).unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, SESSION);
    assert_eq!(
        comments[0].text,
        "Cloud gate L-33 (ignite land) interrupted before writing a verdict (signal 9).\n\
         Last stage: running the integration checks with igcw_[redacted]\n\
         cleanup left a report for igcr_[redacted]",
    );
    assert!(
        ignite_store::hub::tickets::comments(&hubs.db(), &other)
            .unwrap()
            .is_empty()
    );

    hubs.db()
        .execute(
            "UPDATE cloud_tokens SET expires_at = '2000-01-01T00:00:00.000Z' WHERE scope = 'report'",
            [],
        )
        .unwrap();
    assert_eq!(send_failure(report, &body).status, 401);
}
