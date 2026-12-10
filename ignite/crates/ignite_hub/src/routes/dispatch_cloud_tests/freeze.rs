//! A cloud session's release after a landings freeze refused its `ignite land`. During one such
//! freeze the hub recorded every cloud release as the worker giving up, so it offered the
//! finished work to cloud session after cloud session, each of which could only try to land and
//! release again. The session now sends the cause, and the hub holds the saved work as a
//! landing retry until the freeze ends, as it does for a fleet machine's release.

use super::*;

use ignite_core::protocol::cloud::CloudRelease;
use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_core::protocol::hub::ReleaseCause;

use super::super::{CloudWorker, claim_for_cloud, release_for_cloud};

const SESSION: &str = "cse_01AbCdEfGhIjKlMnOpQrStUv";

/// Reserves `ticket` for the cloud and claims it as the cloud session [`SESSION`] does.
fn claimed_in_the_cloud(conn: &mut Connection, ticket: &TicketId, now: Timestamp) -> CloudWorker {
    let reply = ask(conn, "m-1", true, now);
    assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
    let worker = CloudWorker {
        ticket: ticket.clone(),
        machine: format!("cloud-{SESSION}").parse().unwrap(),
        session: SESSION.parse().unwrap(),
    };
    let claimed = claim_for_cloud(conn, &worker, "checkout".parse().unwrap(), now);
    assert_eq!(claimed.status, 200);
    worker
}

fn release(conn: &mut Connection, worker: &CloudWorker, cause: ReleaseCause, now: Timestamp) {
    let saved = format!("refs/ignite/tickets/{}", worker.ticket);
    let body = CloudRelease {
        reason: "Work saved.".to_owned(),
        needs: None,
        files: Vec::new(),
        cause,
        hold: None,
    };
    let reply = release_for_cloud(conn, worker, body, Some(saved), now);
    assert_eq!(reply.status, 200);
}

fn counted_releases(conn: &Connection, ticket: &TicketId) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM ticket_releases WHERE ticket = ?1",
        [ticket.as_str()],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_cloud_release_after_a_freeze_refusal_waits_for_the_freeze_to_end() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 1);
    let work = ticket(&mut conn, "rules update", &[], "engine/src/rules.rs");
    let worker = claimed_in_the_cloud(&mut conn, &work, at(1.0));
    let incident = file(&mut conn, &[("incident", &["incident"], &[])]).remove(0);
    let freeze = Emergency {
        ticket: incident,
        session: "local_commander".parse().unwrap(),
        machine: "m-2".parse().unwrap(),
        declared_at: at(2.0),
        renewed_at: at(2.0),
        scope: EmergencyScope::Landings,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    hub::emergency::impose(&conn, &freeze).unwrap();

    release(&mut conn, &worker, ReleaseCause::LandingFreeze, at(3.0));
    let loaded = hub::tickets::load(&conn, work.as_str()).unwrap().unwrap();
    assert_eq!(loaded.metadata.get("landing_retry"), Some(&json!(true)));
    assert_eq!(counted_releases(&conn, &work), 0);
    let reply = ask(&mut conn, "m-1", true, at(4.0));
    assert!(reply.get("ticket").is_none(), "{reply}");

    hub::emergency::lift(&conn, "tip verified", at(5.0)).unwrap();
    let reply = ask(&mut conn, "m-1", true, at(6.0));
    assert_eq!(reply["ticket"], work.as_str(), "{reply}");
}

/// A session may not claim a cause that names Ignite or the operator ending its work, which the
/// hub does not count: such a release is counted as the session giving up.
#[test]
fn a_cloud_release_cannot_claim_a_cause_that_is_not_its_own() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 1);
    let work = ticket(&mut conn, "rules update", &[], "engine/src/rules.rs");
    let worker = claimed_in_the_cloud(&mut conn, &work, at(1.0));
    release(&mut conn, &worker, ReleaseCause::Stopped, at(2.0));
    assert_eq!(counted_releases(&conn, &work), 1);
}
