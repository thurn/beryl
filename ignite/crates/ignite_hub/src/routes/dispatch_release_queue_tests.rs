//! A cloud landing whose release verdict passed queues its commit, a fleet machine settles it
//! once, and a landing with no passing verdict, or from a fleet machine, queues nothing.

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::protocol::hub::Landed;
use ignite_core::protocol::hub::release_queue::RELEASE_PENDING;
use ignite_store::hub::tickets;

use super::super::tests::{at, claim, file, landed, open, post};

const SESSION: &str = "cse_01AbCdEfGhIjKlMnOpQrStUv";
const COMMIT: &str = "3a9e4c1";

/// A claimed ticket and its landing by [`SESSION`] on `m-1`, naming [`COMMIT`] as its release
/// when `release` is set.
fn claimed_landing(conn: &mut Connection, release: Option<&str>) -> (String, Landed) {
    let id = file(conn, &[("change ignite", &[], &[])])
        .remove(0)
        .to_string();
    let (status, reply) = post(conn, "/claims", &claim(&id, SESSION), at(1.0));
    assert_eq!(status, 200, "{reply}");
    let mut body = landed(&id, SESSION, "fix: ignite");
    if let Some(release) = release {
        body["release"] = json!(release);
    }
    (id, serde_json::from_value(body).unwrap())
}

/// Records the landing as a cloud landing does: through `landed`, which keeps its release.
fn land_as_cloud(conn: &mut Connection, landing: &Landed) {
    let response = super::super::landed(conn, landing, at(2.0), &[]).unwrap();
    assert_eq!(response.status, 200);
}

fn pending(conn: &mut Connection) -> Value {
    let (status, reply) = post(
        conn,
        "/releases/pending",
        &json!({"machine": "m-1"}),
        at(3.0),
    );
    assert_eq!(status, 200, "{reply}");
    reply["pending"].clone()
}

fn settle(conn: &mut Connection, id: &str, outcome: &Value) -> Value {
    let body = json!({"machine": "m-1", "ticket": id, "commit": COMMIT, "outcome": outcome});
    let (status, reply) = post(conn, "/releases/settled", &body, at(4.0));
    assert_eq!(status, 200, "{reply}");
    reply
}

fn comments(conn: &Connection, id: &str) -> Vec<String> {
    tickets::comments(conn, id)
        .unwrap()
        .into_iter()
        .map(|comment| comment.text)
        .collect()
}

#[test]
fn a_cloud_landing_with_a_passing_verdict_stays_queued_until_settled_once() {
    let mut conn = open();
    let (id, landing) = claimed_landing(&mut conn, Some(COMMIT));
    land_as_cloud(&mut conn, &landing);

    assert_eq!(
        pending(&mut conn),
        json!([{"ticket": id, "commit": COMMIT}])
    );
    // Asking again, as a restarted daemon does, finds the same commit.
    assert_eq!(pending(&mut conn).as_array().unwrap().len(), 1);

    let reply = settle(&mut conn, &id, &json!({"outcome": "published"}));
    assert_eq!(reply["settled"], true);
    assert_eq!(pending(&mut conn), json!([]));
    let ticket = tickets::load(&conn, &id).unwrap().unwrap();
    assert!(!ticket.metadata.contains_key(RELEASE_PENDING));
    let said = comments(&conn, &id);
    assert!(
        said.iter()
            .any(|text| text.contains("release ref holds 3a9e4c1")),
        "{said:?}"
    );

    // A repeat, or a second machine's report, changes nothing.
    let again = settle(&mut conn, &id, &json!({"outcome": "published"}));
    assert_eq!(again["settled"], false);
    assert_eq!(comments(&conn, &id).len(), said.len());
}

#[test]
fn a_refused_release_leaves_the_queue_and_says_why() {
    let mut conn = open();
    let (id, landing) = claimed_landing(&mut conn, Some(COMMIT));
    land_as_cloud(&mut conn, &landing);

    settle(
        &mut conn,
        &id,
        &json!({"outcome": "refused", "reason": "it holds b2c3d4e, whose changes the landing lacks"}),
    );

    assert_eq!(pending(&mut conn), json!([]));
    let said = comments(&conn, &id);
    assert!(said.iter().any(|text| text.contains("b2c3d4e")), "{said:?}");
}

#[test]
fn a_landing_without_a_passing_verdict_queues_nothing() {
    let mut conn = open();
    let (_, landing) = claimed_landing(&mut conn, None);
    land_as_cloud(&mut conn, &landing);
    assert_eq!(pending(&mut conn), json!([]));
}

#[test]
fn a_release_that_is_not_the_landed_commit_is_ignored() {
    let mut conn = open();
    let (_, landing) = claimed_landing(&mut conn, Some("b2c3d4e"));
    land_as_cloud(&mut conn, &landing);
    assert_eq!(pending(&mut conn), json!([]));
}

#[test]
fn a_fleet_landing_moves_its_own_release_and_queues_nothing() {
    let mut conn = open();
    let (_, landing) = claimed_landing(&mut conn, Some(COMMIT));
    let (status, reply) = post(&mut conn, "/landed", &json!(landing), at(2.0));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(pending(&mut conn), json!([]));
}
