//! `/tips/candidate/fallback` files the failed verdict of a candidate that a new round replaces
//! with a newer staging tip, since the round that recorded the verdict may never report its
//! culprit search. A failure that a round only observed still waits for a second tip.

use serde_json::{Value, json};

use super::{TestHub, key};

/// Verifies `aaaa`, selects `bbbb` and records `failure` at it through `record`, then replaces
/// `bbbb` with `cccc` as a new round (`superseding`) or as `bbbb`'s own round would.
fn replace_failed_tip(name: &str, record: &str, superseding: bool) -> TestHub {
    let hub = TestHub::start(name);
    hub.post(
        "/tips/verified",
        &json!({"commit": "aaaa", "machine": "m-1", "state": "verified"}),
    );
    let select = json!({"expected": null,
                        "replacement": {"commit": "bbbb", "retry_on_new_tip": false}});
    assert_eq!(hub.post("/tips/candidate/fallback", &select), json!(true));
    let failed = key("rust:a", 1, &Value::Null);
    match record {
        "verdict" => hub.post(
            "/tips/verified",
            &json!({"commit": "bbbb", "machine": "m-1", "state": "failed",
                    "failure": {"checks": [failed], "unverified_commits": []}}),
        ),
        _ => hub.post(
            "/tips/failures",
            &json!({"commit": "bbbb", "checks": [failed]}),
        ),
    };
    let (_, expected) = hub.send("GET", "/tips/candidate", None, false);
    let replace = json!({"expected": expected,
                         "replacement": {"commit": "cccc", "retry_on_new_tip": false},
                         "superseding": superseding});
    assert_eq!(hub.post("/tips/candidate/fallback", &replace), json!(true));
    hub
}

/// The first bad and last good commits of `rust:a`'s regression, if one is filed.
fn regression(hub: &TestHub) -> Option<(String, String)> {
    let conn = hub.conn.lock().unwrap();
    let mut statement = conn
        .prepare("SELECT first_bad, last_good FROM regressions WHERE check_name = 'rust:a'")
        .unwrap();
    let mut rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    rows.next().transpose().unwrap()
}

#[test]
fn a_failed_verdict_replaced_by_a_newer_tip_is_filed_without_a_second_failing_tip() {
    let hub = replace_failed_tip("replaced-verdict", "verdict", true);
    assert_eq!(
        regression(&hub),
        Some(("bbbb".to_owned(), "aaaa".to_owned()))
    );
}

#[test]
fn a_failure_only_observed_at_a_replaced_tip_files_nothing() {
    let hub = replace_failed_tip("replaced-observed", "observed", true);
    assert_eq!(regression(&hub), None);
}

#[test]
fn a_round_moving_its_own_failed_candidate_files_nothing() {
    // After a revert, or on finding the failure repaired at newer staging, the round moves the
    // candidate itself, and neither files a regression.
    let hub = replace_failed_tip("replaced-by-own-round", "verdict", false);
    assert_eq!(regression(&hub), None);
}
