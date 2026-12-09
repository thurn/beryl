//! The operator's fleet-wide hand-off pause and a full emergency hold automatic cloud dispatch
//! of both providers. On 2026-12-08 the operator paused every machine and switched the cloud
//! off for a project rename, but `codex_sessions` kept starting Codex Cloud sessions, whose
//! landings forced the rename to be rebased and gated again.

use super::*;

use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_store::hub::fleet::FleetPause;

/// An ask from the launcher offering both providers, which reserves nothing and says `reason`.
fn assert_held(conn: &mut Connection, ticket: &TicketId, now: Timestamp, reason: &str) {
    let reply = ask_offering(conn, &["claude", "codex"], now);
    assert_eq!(refusal(&reply), reason, "{reply}");
    assert!(
        hub::fleet::reservation_of(conn, ticket.as_str())
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_fleet_pause_or_a_full_emergency_holds_both_cloud_providers() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    // The fleet's settings during the rename: the cloud off for Claude, Codex keeping four open.
    set_cloud_policy(&mut conn, false, 1, 4);
    let work = ticket(&mut conn, "rules update", &[], "engine/src/rules.rs");

    hub::fleet::set_fleet_pause(&conn, FleetPause::Everything, start()).unwrap();
    assert_held(
        &mut conn,
        &work,
        at(1.0),
        "hand-offs are paused across the fleet",
    );

    // A pause that hands off only the tickets holding `master` back gives Codex nothing: its
    // automatic dispatch does not look at what holds `master`.
    hub::fleet::set_fleet_pause(&conn, FleetPause::ExceptHoldingMaster, at(2.0)).unwrap();
    let reply = ask_offering(&mut conn, &["codex"], at(3.0));
    assert!(reply.get("ticket").is_none(), "{reply}");

    hub::fleet::set_fleet_pause(&conn, FleetPause::None, at(4.0)).unwrap();
    let declared_at = at(4.0);
    let incident = file(&mut conn, &[("incident", &["incident"], &[])]).remove(0);
    let full = Emergency {
        ticket: incident.clone(),
        session: "local_commander".parse().unwrap(),
        machine: "m-2".parse().unwrap(),
        declared_at,
        renewed_at: declared_at,
        scope: EmergencyScope::All,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    hub::emergency::impose(&conn, &full).unwrap();
    assert_held(
        &mut conn,
        &work,
        at(5.0),
        &format!("emergency {incident} pauses hand-offs"),
    );

    // A landings-only emergency leaves hand-offs alone, so Codex takes the ticket again.
    let landings = Emergency {
        scope: EmergencyScope::Landings,
        ..full
    };
    hub::emergency::impose(&conn, &landings).unwrap();
    let reply = ask_offering(&mut conn, &["codex"], at(6.0));
    assert_eq!(reply["ticket"], work.as_str(), "{reply}");
    assert_eq!(reply["provider"], "codex");
}
