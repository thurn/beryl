//! A ticket whose text names an `ignite` command that a cloud session is refused, such as
//! `ignite ledger` or `ignite ticket update` of another ticket, needs `fleet`, so it goes to a
//! fleet machine and not the cloud, which would only release it with `--needs fleet`.

use super::*;

/// Files a ticket whose body is `body`, expecting one core.
fn ticket_saying(conn: &mut Connection, title: &str, body: &str) -> TicketId {
    let id = file(conn, &[(title, &[], &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET cores = 1, body = ?2 WHERE id = ?1",
        rusqlite::params![id.as_str(), body],
    )
    .unwrap();
    id
}

#[test]
fn a_ticket_naming_a_hub_only_command_goes_to_a_fleet_machine_and_not_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let round = ticket_saying(
        &mut conn,
        "maintenance round",
        "Read `ignite ledger --hours 168`, then rewrite the notes with \
         `ignite ticket update MMGWN --notes-file notes.md`.",
    );

    let reply = ask(&mut conn, "m-1", true, start());
    assert!(refusal(&reply).contains("such as fleet"), "{reply}");
    let needs = super::super::ticket_needs(&conn, &round).unwrap();
    assert_eq!(needs[0].capability.as_str(), "fleet");
    assert_eq!(
        needs[0].source,
        ignite_core::needs::NeedSource::Command {
            command: "ignite ledger".to_owned()
        }
    );

    // A ticket that updates only its own notes and lands still reaches the cloud.
    let own = ticket_saying(&mut conn, "own notes", "");
    conn.execute(
        "UPDATE tickets SET body = ?2 WHERE id = ?1",
        rusqlite::params![
            own.as_str(),
            format!(
                "Record the choice with `ignite ticket update {own} --notes`, then `ignite land`."
            )
        ],
    )
    .unwrap();
    let reply = ask(&mut conn, "m-1", true, at(1.0));
    assert_eq!(reply["ticket"], own.as_str(), "{reply}");

    // Every fleet machine offers `fleet`.
    let reply = ask(&mut conn, "m-2", false, at(2.0));
    assert_eq!(reply["ticket"], round.as_str(), "{reply}");
}
