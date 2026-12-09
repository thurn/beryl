use ignite_core::protocol::cloud::{CLOUD_ROUTES, TokenScope};
use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_store::hub::emergency;
use serde_json::json;

use super::support::*;

#[test]
fn a_work_token_reads_the_emergency_in_force() {
    let hubs = Hubs::start("emergency");
    let ticket = hubs.create("Cloud work", None);
    let tokens = hubs.session(&ticket);
    let work = Some(tokens.work.as_str());

    let reply = hubs.cloud("GET", "/emergency", work, b"");
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json(), json!({ "emergency": null }));

    let declared_at = now();
    let freeze = Emergency {
        ticket: hubs.create("Landing freeze", None).parse().unwrap(),
        session: "local_incident".parse().unwrap(),
        machine: "m-1".parse().unwrap(),
        declared_at,
        renewed_at: declared_at,
        scope: EmergencyScope::Landings,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    emergency::impose(&hubs.db(), &freeze).unwrap();

    let reply = hubs.cloud("GET", "/emergency", work, b"");
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.json(), json!({ "emergency": freeze }));

    for token in [None, Some(tokens.report.as_str())] {
        let reply = hubs.cloud("GET", "/emergency", token, b"");
        assert_eq!(reply.status, 401, "{}", reply.text());
        assert_eq!(reply.json(), json!({}));
    }
}

#[test]
fn every_registered_route_reaches_a_handler_through_the_cloud_listener() {
    let hubs = Hubs::start("registry");
    let ticket = hubs.create("Cloud work", None);
    let tokens = hubs.session(&ticket);

    for route in CLOUD_ROUTES {
        let path = route
            .path
            .replace("{id}", &ticket)
            .replace("{name}", "absent.png");
        let token = match route.scope {
            Some(TokenScope::Work) => Some(tokens.work.as_str()),
            Some(TokenScope::Report) => Some(tokens.report.as_str()),
            None => None,
        };
        // An empty body reaches each handler without a claim, landing or release.
        let reply = hubs.cloud(route.method, &path, token, b"");
        assert!(
            matches!(reply.status, 200 | 400 | 404) && reply.json()["error"] != "Unknown route",
            "{} {path}: {} {}",
            route.method,
            reply.status,
            reply.text()
        );
    }
}

/// An attached long verb in a cloud session reports progress with its work token. The hub
/// stamps it with its own clock on that token, which the cloud launcher reads to tell a busy
/// session from a silent one.
#[test]
fn a_work_token_reports_progress_on_itself_stamped_by_the_hub() {
    let hubs = Hubs::start("progress");
    let ticket = hubs.create("Cloud work", None);
    let tokens = hubs.session(&ticket);
    let work = Some(tokens.work.as_str());
    let stored = || -> (Option<String>, Option<String>) {
        hubs.db()
            .query_row(
                "SELECT progress_at, progress_verb FROM cloud_tokens
                  WHERE ticket = ?1 AND scope = 'work'",
                [&ticket],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(stored(), (None, None));

    let before = now();
    let reply = hubs.cloud("POST", "/progress", work, br#"{"verb":"land"}"#);
    assert_eq!(reply.status, 200, "{}", reply.text());
    let (at, verb) = stored();
    let at = at.unwrap();
    assert!(at >= before.to_string(), "{at} before {before}");
    assert_eq!(verb.as_deref(), Some("land"));

    // A malformed verb, and a report token, change nothing.
    let bad = hubs.cloud("POST", "/progress", work, br#"{"verb":"land; rm"}"#);
    assert_eq!(bad.status, 400, "{}", bad.text());
    let report = Some(tokens.report.as_str());
    let refused = hubs.cloud("POST", "/progress", report, br#"{"verb":"check"}"#);
    assert_eq!(refused.status, 401, "{}", refused.text());
    assert_eq!(stored(), (Some(at), Some("land".to_owned())));
}

/// `ignite pool stop` on a cloud session's ticket revokes the session's work token. A cloud
/// session sends no heartbeat, so the stop order alone never reached it, and during an incident
/// a stopped cloud session landed about 35 minutes after it was stopped.
#[test]
fn a_stop_revokes_a_cloud_sessions_work_token() {
    let hubs = Hubs::start("stop");
    let ticket = hubs.create("Cloud work", None);
    let tokens = hubs.session(&ticket);
    let work = Some(tokens.work.as_str());
    let claimed = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claimed.status, 200, "{}", claimed.text());
    let session: String = hubs
        .db()
        .query_row(
            "SELECT session FROM tickets WHERE id = ?1",
            [&ticket],
            |row| row.get(0),
        )
        .unwrap();

    let order = json!({"ticket": ticket, "session": session, "reason": "stopped", "by": "ic"});
    let stopped = send(
        hubs.private(),
        "POST",
        "/pj/api/stop",
        Some(&hubs.machine_token),
        order.to_string().as_bytes(),
    );
    assert_eq!(stopped.status, 200, "{}", stopped.text());

    let reply = hubs.cloud("GET", "/emergency", work, b"");
    assert_eq!(reply.status, 401, "{}", reply.text());
}
