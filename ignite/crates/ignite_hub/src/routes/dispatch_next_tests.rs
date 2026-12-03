//! `POST /next` chooses in a read snapshot and writes only what it chose, so the choice never
//! holds SQLite's write lock, and a ticket another machine reserves in between is not reserved
//! twice.

use std::path::PathBuf;
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};
use serde_json::Value;

use ignite_core::ids::TicketId;
use ignite_core::protocol::hub::{MachineFree, Reservation};
use ignite_store::hub::{self, fleet};

use super::super::tests::{file, free, share_providers, start};
use super::queue::choice::Pick;
use super::{Phases, Plan, TAKEN, choose, next_with, read_only};

/// A hub database in a file, so that two connections can share it, with `names` filed as
/// ready tickets under an active epic.
fn hub_file(test: &str, names: &[&str]) -> (PathBuf, Connection, Vec<TicketId>) {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-next-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.db");
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    let mut conn = hub::open(&path).unwrap();
    share_providers(&mut conn, &["claude", "codex"]);
    let specs: Vec<(&str, &[&str], &[usize])> =
        names.iter().map(|name| (*name, &[][..], &[][..])).collect();
    let ids = file(&mut conn, &specs);
    (dir, conn, ids)
}

fn asking(sessions: &[&str]) -> MachineFree {
    let mut free: MachineFree = serde_json::from_value(free("m-1", sessions)).unwrap();
    free.explain = true;
    free
}

/// The ticket of a plan that reserves a new ticket.
fn chosen(plan: &Plan) -> Option<&TicketId> {
    match plan {
        Plan::Queue { choice, .. } => match &choice.pick {
            Pick::New { candidate, .. } => Some(&candidate.ticket),
            _ => None,
        },
        _ => None,
    }
}

/// Reserves `ticket` for another machine, as a `/next` from it that wrote first would.
fn reserve_elsewhere(conn: &Connection, ticket: &TicketId, session: &str) {
    fleet::reserve(
        conn,
        &Reservation {
            ticket: ticket.clone(),
            machine: "m-2".parse().unwrap(),
            session: session.parse().unwrap(),
            expires_at: fleet::reservation_expiry(start()),
            code: "0000beef".to_owned(),
            provider: None,
            master_blocker: false,
        },
    )
    .unwrap();
}

/// Runs `/next` for `free`, calling `between` after each choice, and returns the reply.
fn ask(conn: &mut Connection, free: &MachineFree, between: &mut dyn FnMut(&Plan)) -> Value {
    let Ok(response) = next_with(conn, free, start(), &mut Phases::new(), between) else {
        panic!("/next failed");
    };
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

#[test]
fn the_choice_is_made_while_another_connection_holds_the_write_lock() {
    let (dir, mut writer, ids) = hub_file("locked", &["only"]);
    let mut reader = hub::open(&dir.join("hub.db")).unwrap();
    reader.busy_timeout(Duration::ZERO).unwrap();
    let held = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let free = asking(&["local_a"]);
    let Ok(plan) = read_only(&mut reader, |snapshot| choose(snapshot, &free, start())) else {
        panic!("the choice needed the write lock");
    };
    assert_eq!(chosen(&plan), Some(&ids[0]));
    drop(held);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_ticket_reserved_between_choice_and_write_is_passed_over_for_the_next() {
    let (dir, mut conn, _) = hub_file("taken", &["first", "second"]);
    let other = hub::open(&dir.join("hub.db")).unwrap();
    let mut taken = None;
    let reply = ask(&mut conn, &asking(&["local_a"]), &mut |plan| {
        if taken.is_none() {
            let ticket = chosen(plan).unwrap().clone();
            reserve_elsewhere(&other, &ticket, "local_other");
            taken = Some(ticket);
        }
    });
    let taken = taken.unwrap();
    let got = reply["ticket"].as_str().expect("a reservation");
    assert_ne!(got, taken.as_str());
    let holders: Vec<(String, String)> = conn
        .prepare("SELECT ticket, machine FROM reservations ORDER BY ticket")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut expected = vec![
        (taken.to_string(), "m-2".to_owned()),
        (got.to_owned(), "m-1".to_owned()),
    ];
    expected.sort();
    assert_eq!(holders, expected);
    drop(other);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_second_ticket_taken_while_choosing_answers_nothing() {
    let (dir, mut conn, _) = hub_file("twice", &["first", "second", "third"]);
    let other = hub::open(&dir.join("hub.db")).unwrap();
    let mut round = 0;
    let reply = ask(&mut conn, &asking(&["local_a"]), &mut |plan| {
        round += 1;
        let ticket = chosen(plan).unwrap().clone();
        reserve_elsewhere(&other, &ticket, &format!("local_other_{round}"));
    });
    assert_eq!(round, 2);
    assert_eq!(reply["nothing"], TAKEN);
    drop(other);
    let _ = std::fs::remove_dir_all(&dir);
}
