//! The last probe turn that passed for each CLI app, so that a restarted daemon offers the app's
//! slots without waiting for a new probe when its CLI program has not changed.

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::local::rows::CliProbe;

/// `app`'s last passed probe, if one is stored.
pub fn get(conn: &Connection, app: &str) -> Result<Option<CliProbe>> {
    Ok(conn
        .query_row(
            "SELECT app, program, passed_at FROM cli_probes WHERE app = ?1",
            [app],
            |row| {
                Ok(CliProbe {
                    app: row.get(0)?,
                    program: row.get(1)?,
                    passed_at: row.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Records a passed probe, replacing the app's earlier one.
pub fn put(conn: &Connection, probe: &CliProbe) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO cli_probes (app, program, passed_at) VALUES (?1, ?2, ?3)",
        params![probe.app, probe.program, probe.passed_at],
    )?;
    Ok(())
}

/// Forgets `app`'s passed probe, as when the app is put on a CLI hold.
pub fn forget(conn: &Connection, app: &str) -> Result<()> {
    conn.execute("DELETE FROM cli_probes WHERE app = ?1", [app])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::open_in_memory;

    fn probe(program: &str, at: &str) -> CliProbe {
        CliProbe {
            app: "claude".to_owned(),
            program: program.to_owned(),
            passed_at: at.to_owned(),
        }
    }

    #[test]
    fn a_pass_replaces_the_last_and_a_hold_forgets_it() {
        let conn = open_in_memory().unwrap();
        assert_eq!(get(&conn, "claude").unwrap(), None);
        put(&conn, &probe("/bin/claude-1", "t1")).unwrap();
        put(&conn, &probe("/bin/claude-2", "t2")).unwrap();
        assert_eq!(
            get(&conn, "claude").unwrap(),
            Some(probe("/bin/claude-2", "t2"))
        );
        forget(&conn, "claude").unwrap();
        assert_eq!(get(&conn, "claude").unwrap(), None);
    }
}
