//! `ignite release --hold-until` keeps the released ticket from the pool until a time passes or
//! the landings freeze ends (see `crate::upkeep::freeze_holds`).

use rusqlite::Connection;
use serde_json::json;

use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::emergency::{EMERGENCY_LASTS_S, Emergency, EmergencyScope};
use ignite_core::time::Timestamp;
use ignite_store::hub::{emergency, tickets};

use super::super::tests::{at, claim, file, free, open, post, register, release};
use crate::upkeep::freeze_holds::{self, HOLD_FREEZE};

/// Files one ticket, has `local_a` claim it and release it with `hold` at `at(1)`.
fn release_held(
    conn: &mut Connection,
    hold: serde_json::Value,
) -> (String, (u16, serde_json::Value)) {
    register(conn);
    let id = file(conn, &[("Paused work", &[], &[])])[0].to_string();
    assert_eq!(
        post(conn, "/claims", &claim(&id, "local_a"), at(0.0)).0,
        200
    );
    let mut body = release(&id, "local_a");
    body["hold"] = hold;
    let reply = post(conn, "/release", &body, at(1.0));
    (id, reply)
}

/// Whether the pool offers `id` at `now`, both as `ignite ticket ready` lists it and to an
/// idle worker asking for work. Asking reserves the ticket, so each ask names a new worker.
fn offered(conn: &mut Connection, id: &str, session: &str, now: Timestamp) -> bool {
    let ready = tickets::ready(conn, now)
        .unwrap()
        .iter()
        .any(|ready| ready.as_str() == id);
    let (status, reply) = post(conn, "/next", &free("m-1", &[session]), now);
    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["ticket"].as_str() == Some(id), ready, "{reply}");
    ready
}

/// A landings freeze declared at `declared` on a ticket other than the held one.
fn freeze(conn: &Connection, declared: Timestamp) -> Emergency {
    let freeze = Emergency {
        ticket: TicketId::new("J9FRZ").unwrap(),
        session: SessionId::new("ignite-upkeep").unwrap(),
        machine: MachineId::new("hub").unwrap(),
        declared_at: declared,
        renewed_at: declared,
        scope: EmergencyScope::Landings,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    emergency::impose(conn, &freeze).unwrap();
    freeze
}

fn comments(conn: &Connection, id: &str) -> String {
    tickets::comments(conn, id)
        .unwrap()
        .into_iter()
        .map(|c| c.text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_ticket_held_until_a_time_is_not_offered_before_it() {
    let mut conn = open();
    let (id, (status, reply)) = release_held(&mut conn, json!({"until": at(3600.0)}));
    assert_eq!(status, 200, "{reply}");
    assert!(!offered(&mut conn, &id, "local_b", at(60.0)));
    assert!(comments(&conn, &id).contains("Held until"));
    assert!(offered(&mut conn, &id, "local_c", at(3601.0)));
}

#[test]
fn a_hold_until_a_time_already_past_is_refused() {
    let mut conn = open();
    let (id, (status, reply)) = release_held(&mut conn, json!({"until": at(0.5)}));
    assert_eq!(status, 400, "{reply}");
    assert!(
        tickets::load(&conn, &id)
            .unwrap()
            .unwrap()
            .assignee
            .is_some()
    );
}

#[test]
fn a_ticket_held_until_the_freeze_waits_for_it_to_end_however_long_it_lasts() {
    let mut conn = open();
    let declared = freeze(&conn, at(0.0));
    let (id, (status, reply)) = release_held(&mut conn, json!("freeze"));
    assert_eq!(status, 200, "{reply}");
    let ticket = tickets::load(&conn, &id).unwrap().unwrap();
    assert_eq!(ticket.defer_until, Some(declared.expires_at()));
    assert!(ticket.metadata.contains_key(HOLD_FREEZE));
    assert!(!offered(&mut conn, &id, "local_b", at(60.0)));

    // Upkeep renews the freeze past its first two hours, and the hold follows it.
    let renewed_at = at(EMERGENCY_LASTS_S - 60.0);
    let renewed = freeze(&conn, renewed_at);
    assert_eq!(freeze_holds::sync(&mut conn, renewed_at).unwrap(), 0);
    let after_first_expiry = at(EMERGENCY_LASTS_S + 60.0);
    assert!(!offered(&mut conn, &id, "local_c", after_first_expiry));
    let moved = tickets::load(&conn, &id).unwrap().unwrap();
    assert_eq!(moved.defer_until, Some(renewed.expires_at()));

    // `master` catches up and the freeze ends early: the next sync ends the hold.
    emergency::clear(&conn).unwrap();
    assert_eq!(
        freeze_holds::sync(&mut conn, after_first_expiry).unwrap(),
        1
    );
    let ended = tickets::load(&conn, &id).unwrap().unwrap();
    assert_eq!(ended.defer_until, None);
    assert!(!ended.metadata.contains_key(HOLD_FREEZE));
    assert!(comments(&conn, &id).contains("The landings freeze ended"));
    assert!(offered(&mut conn, &id, "local_d", after_first_expiry));
}

#[test]
fn a_hold_until_the_freeze_holds_nothing_when_no_freeze_is_in_force() {
    let mut conn = open();
    let (id, (status, reply)) = release_held(&mut conn, json!("freeze"));
    assert_eq!(status, 200, "{reply}");
    assert!(comments(&conn, &id).contains("Not held"));
    assert!(offered(&mut conn, &id, "local_b", at(60.0)));
}

#[test]
fn a_held_release_is_not_counted_against_the_ticket() {
    let mut conn = open();
    let (id, _) = release_held(&mut conn, json!({"until": at(60.0)}));
    for (i, session) in ["local_b", "local_c"].into_iter().enumerate() {
        let now = at(120.0 + 10.0 * i as f64);
        assert_eq!(post(&mut conn, "/claims", &claim(&id, session), now).0, 200);
        let mut body = release(&id, session);
        body["hold"] = json!({"until": now.plus_seconds(5.0)});
        assert_eq!(
            post(&mut conn, "/release", &body, now.plus_seconds(1.0)).0,
            200
        );
    }
    assert!(offered(&mut conn, &id, "local_d", at(200.0)));
}
