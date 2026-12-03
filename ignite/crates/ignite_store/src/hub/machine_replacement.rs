//! A machine that registers under a name already held by a record with a different ID replaces
//! that record.
//!
//! A daemon creates its machine ID once and keeps it in its local state, so a reinstalled machine
//! registers again under its old hostname with a new ID. On 2026-12-03 cygnus did this: the hub
//! kept its old record, which would never report again, beside the new one. `ignite fleet` listed
//! cygnus twice, and upkeep kept a silent-machine ticket about the old ID open, because that ID
//! never sent another heartbeat.
//!
//! The hub now keeps the old record, for the names of tickets and records that refer to its ID,
//! but sets its `replaced_by` to the new ID. [`super::fleet::machines`] leaves replaced records
//! out, open tickets worked on the old ID move to the new one, and upkeep counts a fault about a
//! replaced machine as cleared.

use std::collections::BTreeMap;

use rusqlite::{Connection, Transaction, params};

use ignite_core::protocol::tickets::FeedChange;

use crate::hub::feed;
use crate::{Result, StoreError};

/// The open tickets worked on a machine that `?1` replaced.
const PINNED: &str = "status != 'closed'
     AND machine IN (SELECT id FROM machines WHERE replaced_by = ?1)";

/// Marks every other record named `name` as replaced by the machine `id`, and moves the open
/// tickets worked on those records to `id`. The caller runs it in the transaction that registers
/// `id`.
pub fn replace_namesakes(conn: &Connection, id: &str, name: &str) -> Result<()> {
    conn.execute(
        "UPDATE machines SET replaced_by = ?1 WHERE name = ?2 AND id != ?1",
        params![id, name],
    )?;
    // A closed ticket's machine records who worked it, so only open tickets move. Each moved
    // ticket is a change that clients following the feed must read again.
    let pinned: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM tickets WHERE {PINNED}"),
        [id],
        |row| row.get(0),
    )?;
    if pinned == 0 {
        return Ok(());
    }
    let seq = feed::next_seq(conn)?;
    let moved: Vec<String> = conn
        .prepare(&format!(
            "UPDATE tickets SET machine = ?1, version = ?2 WHERE {PINNED} RETURNING id"
        ))?
        .query_map(params![id, seq.0 as i64], |row| row.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    for ticket in moved {
        let ticket = ticket
            .parse()
            .map_err(|e: ignite_core::ids::IdError| StoreError::Invalid(e.to_string()))?;
        let change = FeedChange {
            seq,
            kind: "ticket".to_owned(),
            ticket: Some(ticket),
            name: None,
        };
        feed::record(conn, &change)?;
    }
    Ok(())
}

/// Each replaced machine's ID, mapped to the ID of the machine that replaced it.
pub fn replaced(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let replaced = conn
        .prepare("SELECT id, replaced_by FROM machines WHERE replaced_by IS NOT NULL")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(replaced)
}

/// The migration that adds `replaced_by`: for each name with several records, the record seen
/// most recently replaces the others.
pub(crate) fn backfill(tx: &Transaction<'_>) -> Result<()> {
    let newest: Vec<(String, String)> = tx
        .prepare(
            "SELECT name, (SELECT newest.id FROM machines AS newest
                           WHERE newest.name = machines.name
                           ORDER BY newest.last_seen DESC, newest.id DESC LIMIT 1)
             FROM machines GROUP BY name HAVING COUNT(*) > 1",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    for (name, id) in newest {
        replace_namesakes(tx, &id, &name)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ignite_core::config::Os;
    use ignite_core::protocol::hub::MachineRegister;
    use ignite_core::time::Timestamp;

    use super::*;
    use crate::hub::{self, fleet};

    fn at(seconds: f64) -> Timestamp {
        Timestamp::parse("2026-12-03T10:00:00Z")
            .unwrap()
            .plus_seconds(seconds)
    }

    fn register(conn: &Connection, id: &str, name: &str, now: Timestamp) {
        let message = MachineRegister {
            machine: id.parse().unwrap(),
            name: name.to_owned(),
            os: Os::Linux,
            cores: 16,
            memory_mb: 32_768,
            families: Vec::new(),
            version: "v".to_owned(),
        };
        fleet::register(conn, &message, now).unwrap();
    }

    fn add_ticket(conn: &Connection, id: &str, status: &str, machine: &str) {
        conn.execute(
            "INSERT INTO tickets (id, title, status, created_at, created_by, updated_at, version,
                                  machine)
             VALUES (?1, 't', ?2, '2026-12-03T00:00:00.000Z', 'x', '2026-12-03T00:00:00.000Z',
                     0, ?3)",
            params![id, status, machine],
        )
        .unwrap();
    }

    fn machine_of(conn: &Connection, ticket: &str) -> String {
        conn.query_row(
            "SELECT machine FROM tickets WHERE id = ?1",
            [ticket],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn registering_a_name_under_a_new_id_replaces_the_old_record() {
        let conn = hub::open_in_memory().unwrap();
        register(&conn, "m-1d943bdd", "cygnus", at(0.0));
        register(&conn, "m-jarvis", "jarvis", at(0.0));
        add_ticket(&conn, "T1.1", "in_progress", "m-1d943bdd");
        add_ticket(&conn, "T1.2", "closed", "m-1d943bdd");
        let before = feed::current(&conn).unwrap();

        register(&conn, "m-7502c9a2", "cygnus", at(60.0));

        let live: Vec<(String, String)> = fleet::machines(&conn)
            .unwrap()
            .into_iter()
            .map(|machine| (machine.name, machine.id))
            .collect();
        assert_eq!(
            live,
            [("cygnus", "m-7502c9a2"), ("jarvis", "m-jarvis")]
                .map(|(name, id)| (name.to_owned(), id.to_owned()))
        );
        assert_eq!(
            replaced(&conn).unwrap(),
            BTreeMap::from([("m-1d943bdd".to_owned(), "m-7502c9a2".to_owned())])
        );
        assert_eq!(machine_of(&conn, "T1.1"), "m-7502c9a2");
        assert_eq!(machine_of(&conn, "T1.2"), "m-1d943bdd");
        let changes = feed::since(&conn, before, 100).unwrap().changes;
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].ticket.as_ref().unwrap().as_str(), "T1.1");
        // The old name lookup still answers, for records that name the old ID.
        assert_eq!(
            fleet::name_of(&conn, "m-1d943bdd").unwrap().as_deref(),
            Some("cygnus")
        );
    }

    #[test]
    fn an_old_id_that_registers_again_takes_its_name_back() {
        let conn = hub::open_in_memory().unwrap();
        register(&conn, "m-a", "cygnus", at(0.0));
        register(&conn, "m-b", "cygnus", at(60.0));
        register(&conn, "m-a", "cygnus", at(120.0));
        let live: Vec<String> = fleet::machines(&conn)
            .unwrap()
            .into_iter()
            .map(|machine| machine.id)
            .collect();
        assert_eq!(live, ["m-a"]);
        assert_eq!(
            replaced(&conn).unwrap(),
            BTreeMap::from([("m-b".to_owned(), "m-a".to_owned())])
        );
    }

    #[test]
    fn the_migration_keeps_the_record_seen_last_for_each_name() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        let before = hub::MIGRATIONS
            .iter()
            .position(|migration| migration.sql.contains("replaced_by"))
            .unwrap();
        crate::migrate::apply(&mut conn, &hub::MIGRATIONS[..before]).unwrap();
        for (id, name, seen) in [
            ("m-1d943bdd", "cygnus", "2026-12-02T00:00:00.000Z"),
            ("m-7502c9a2", "cygnus", "2026-12-03T00:00:00.000Z"),
            ("m-jarvis", "jarvis", "2026-12-01T00:00:00.000Z"),
        ] {
            conn.execute(
                "INSERT INTO machines (id, name, os, cores, memory_mb, version, last_seen)
                 VALUES (?1, ?2, 'linux', 1, 1, 'v', ?3)",
                params![id, name, seen],
            )
            .unwrap();
        }
        add_ticket(&conn, "T1.1", "open", "m-1d943bdd");
        crate::migrate::apply(&mut conn, hub::MIGRATIONS).unwrap();
        assert_eq!(
            replaced(&conn).unwrap(),
            BTreeMap::from([("m-1d943bdd".to_owned(), "m-7502c9a2".to_owned())])
        );
        assert_eq!(machine_of(&conn, "T1.1"), "m-7502c9a2");
    }
}
