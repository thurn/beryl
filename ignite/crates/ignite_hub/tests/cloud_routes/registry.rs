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
