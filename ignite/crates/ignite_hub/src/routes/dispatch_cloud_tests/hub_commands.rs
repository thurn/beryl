//! A ticket whose text names an `ignite` command that only a fleet machine can run, such as a
//! vizier round that reads `ignite ledger`, needs `fleet`, so the cloud is not offered it and a
//! fleet machine is. Before, the cloud took such tickets and released them with `--needs fleet`.

use super::*;

/// Sets the ticket's body, as a scheduled ticket's copy of its template's body is set.
fn set_body(conn: &Connection, id: &TicketId, body: &str) {
    conn.execute(
        "UPDATE tickets SET body = ?2 WHERE id = ?1",
        rusqlite::params![id.as_str(), body],
    )
    .unwrap();
}

#[test]
fn a_ticket_naming_a_hub_command_goes_to_a_fleet_machine_and_not_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let round = ticket(&mut conn, "vizier round", &[], "docs/vizier.md");
    set_body(
        &conn,
        &round,
        "Read `ignite ledger --hours 24` and the Fleet page, then rebalance.",
    );

    let reply = ask(&mut conn, "m-1", true, start());
    assert!(reply.get("ticket").is_none(), "{reply}");
    assert!(refusal(&reply).contains("such as fleet"), "{reply}");
    let needs = super::super::ticket_needs(&conn, &round).unwrap();
    assert_eq!(
        needs[0].source,
        ignite_core::needs::NeedSource::Command {
            command: "ignite ledger".to_owned()
        }
    );

    // A ticket that names only commands a cloud session may run still reaches the cloud.
    let audit = ticket(&mut conn, "audit", &[], "docs/audit.md");
    set_body(
        &conn,
        &audit,
        "Read `ignite ticket show TX1`, and finish with `ignite close -m <why>`.",
    );
    let reply = ask(&mut conn, "m-1", true, at(1.0));
    assert_eq!(reply["ticket"], audit.as_str(), "{reply}");

    // A fleet machine is offered the round.
    let reply = ask(&mut conn, "m-2", false, at(2.0));
    assert_eq!(reply["ticket"], round.as_str(), "{reply}");
}
