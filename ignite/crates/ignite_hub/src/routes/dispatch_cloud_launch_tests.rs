//! The hub claims a cloud ticket for its session when the launcher registers the session, so
//! the ticket is in progress while the container clones and builds, and the launcher's give-back
//! of a session that never ran `ignite start` reopens the ticket without counting against it.

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::config::CloudPool;
use ignite_core::ids::TicketId;
use ignite_core::time::Timestamp;
use ignite_store::hub::cloud_tokens;

use super::super::families::routing::Routing;
use super::super::tests::{at, file, open, register, start};

const SESSION: &str = "cse_01AbCdEfGhIjKlMnOpQrStUv";

/// A hub whose cloud's launcher is `jarvis` (`m-1`), with one ticket reserved for the cloud and
/// its code minted, as dispatch and the launch route leave it.
fn reserved() -> (Connection, TicketId) {
    let mut conn = open();
    register(&mut conn);
    Routing {
        cloud: Some(CloudPool {
            launcher: "jarvis".to_owned(),
            environment: "env_test".to_owned(),
            repository: "https://example.com/repository".to_owned(),
            skips: BTreeMap::new(),
            refuse_paths: Vec::new(),
            offers: Vec::new(),
            cores: 4,
            tree_ceiling_gb: None,
            repack_paths: Vec::new(),
            reclaim: BTreeMap::new(),
            outside_reclaim: BTreeMap::new(),
            launch_tier: "haiku".to_owned(),
            program: "claude".to_owned(),
            listener: Some("https://hub.example:8444".to_owned()),
            delegates: BTreeMap::new(),
            codex: None,
        }),
        ..Routing::default()
    }
    .publish(&conn)
    .unwrap();
    let ticket = file(&mut conn, &[("cloud work", &[], &[])]).remove(0);
    conn.execute(
        "INSERT INTO reservations (ticket, machine, session, expires_at, code, provider)
         VALUES (?1, 'cloud', 'launcher', ?2, 'reservation-code', 'claude')",
        rusqlite::params![ticket.as_str(), at(600.0).to_string()],
    )
    .unwrap();
    cloud_tokens::mint_code(&conn, &ticket, start()).unwrap();
    (conn, ticket)
}

/// A request from the launcher to the cloud's private routes.
fn launcher(conn: &mut Connection, path: &str, body: &Value, now: Timestamp) -> (u16, Value) {
    let request = super::super::super::Request {
        method: "POST".into(),
        path: path.into(),
        query: Vec::new(),
        writer: Some(crate::auth::Writer {
            machine: "m-1".parse().unwrap(),
            actor: "test".into(),
        }),
        body: serde_json::to_vec(body).unwrap(),
        headers: Vec::new(),
    };
    let response = crate::routes::cloud::handle_private(conn, &request, now).expect("a route");
    let body = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (response.status, body)
}

fn register_session(conn: &mut Connection, ticket: &TicketId) -> Value {
    let body = json!({"ticket": ticket, "session": SESSION, "tier": "light",
                      "routine": "trig_1", "started_at": at(1.0)});
    let (status, reply) = launcher(conn, "/cloud/sessions", &body, at(1.0));
    assert_eq!(status, 200, "{reply}");
    reply
}

/// The ticket's status, machine and tree.
fn held(conn: &Connection, ticket: &TicketId) -> (String, Option<String>, Option<String>) {
    conn.query_row(
        "SELECT status, machine, tree FROM tickets WHERE id = ?1",
        [ticket.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .unwrap()
}

/// What the launcher sees of the cloud's sessions: the session each names, if any.
fn open_sessions(conn: &Connection) -> Vec<Option<String>> {
    super::super::cloud_status(conn, at(2.0))
        .unwrap()
        .unwrap()
        .sessions
        .into_iter()
        .map(|open| open.session)
        .collect()
}

#[test]
fn a_registered_session_holds_its_ticket_and_names_itself_once_it_claims() {
    let (mut conn, ticket) = reserved();
    assert_eq!(register_session(&mut conn, &ticket)["accepted"], true);
    let machine = format!("cloud-{SESSION}");
    assert_eq!(
        held(&conn, &ticket),
        ("in_progress".to_owned(), Some(machine.clone()), None)
    );
    // The launcher still watches it as a session that has not claimed.
    assert_eq!(open_sessions(&conn), [None]);

    // The session's own claim, after its clone and build, records its tree.
    let worker = super::super::CloudWorker {
        ticket: ticket.clone(),
        machine: machine.parse().unwrap(),
        session: SESSION.parse().unwrap(),
    };
    let reply = super::super::claim_for_cloud(&mut conn, &worker, "t".parse().unwrap(), at(2.0));
    assert_eq!(reply.status, 200);
    assert_eq!(
        held(&conn, &ticket),
        (
            "in_progress".to_owned(),
            Some(machine),
            Some("t".to_owned())
        )
    );
    assert_eq!(open_sessions(&conn), [Some(SESSION.to_owned())]);
}

#[test]
fn a_session_that_never_started_is_given_back_without_counting_against_the_ticket() {
    for reservation_only in [false, true] {
        let (mut conn, ticket) = reserved();
        assert_eq!(register_session(&mut conn, &ticket)["accepted"], true);
        let release = json!({"ticket": ticket, "session": SESSION,
                             "reservation_only": reservation_only,
                             "reason": "the cloud session posted nothing"});
        let (status, reply) = launcher(&mut conn, "/cloud/sessions/release", &release, at(3.0));
        assert_eq!((status, &reply), (200, &json!({"released": true})));
        assert_eq!(held(&conn, &ticket), ("open".to_owned(), None, None));
        // Only a release that counts against the ticket is recorded.
        let counted: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM ticket_releases WHERE ticket = ?1",
                [ticket.as_str()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(counted, 0, "reservation_only {reservation_only}");
    }
}

#[test]
fn a_session_that_started_keeps_its_ticket_through_a_reservation_only_release() {
    let (mut conn, ticket) = reserved();
    register_session(&mut conn, &ticket);
    conn.execute(
        "UPDATE tickets SET tree = 't' WHERE id = ?1",
        [ticket.as_str()],
    )
    .unwrap();
    let release = json!({"ticket": ticket, "session": SESSION, "reservation_only": true,
                         "reason": "the thread finished its turn"});
    let (_, reply) = launcher(&mut conn, "/cloud/sessions/release", &release, at(3.0));
    assert_eq!(reply, json!({"released": false}));
    assert_eq!(held(&conn, &ticket).0, "in_progress");
}

#[test]
fn a_registration_after_the_reservation_ended_claims_nothing() {
    let (mut conn, ticket) = reserved();
    conn.execute("DELETE FROM reservations", []).unwrap();
    assert_eq!(register_session(&mut conn, &ticket)["accepted"], false);
    assert_eq!(held(&conn, &ticket), ("open".to_owned(), None, None));
}
