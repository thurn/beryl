//! Dropping the hub's state for checks that were renamed.
//!
//! After a project renames its crates, every check name that contained the old crate prefix
//! gets a counterpart under the new prefix. The old names never run again, but their rows stay:
//! `ignite flaky list` shows them, and a regression ticket that holds one is never settled
//! because the check never gets a result. This module finds those rows and removes them. It
//! takes both prefixes as arguments, so it names nothing of the project it runs for.

use rusqlite::{Connection, params};

use crate::Result;

/// Every check in `checks` whose name contains `from` and whose name with the first `from`
/// replaced by `to` is also a row of `checks`, as `(old, new)` pairs ordered by old name.
/// A check with no such counterpart is not listed: nothing proves it was renamed.
pub fn renamed(conn: &Connection, from: &str, to: &str) -> Result<Vec<(String, String)>> {
    if from.is_empty() || from == to {
        return Ok(Vec::new());
    }
    let mut select = conn.prepare("SELECT name FROM checks ORDER BY name")?;
    let names = select
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<std::collections::BTreeSet<String>>>()?;
    Ok(names
        .iter()
        .filter(|old| old.contains(from))
        .map(|old| (old.clone(), old.replacen(from, to, 1)))
        .filter(|(_, new)| names.contains(new))
        .collect())
}

/// Deletes every row about the named checks: the check itself, its flaky records, hand
/// switches, fix outcomes, run counts, costs and regression. Cached results are left to their
/// own expiry. Run it in the transaction that also updates the tickets that held the checks.
pub fn drop_rows(conn: &Connection, checks: &[String]) -> Result<()> {
    for check in checks {
        for table in [
            "flaky",
            "check_state_changes",
            "check_fix_outcomes",
            "check_stats",
            "check_costs",
            "regressions",
        ] {
            conn.execute(
                &format!("DELETE FROM {table} WHERE check_name = ?1"),
                params![check],
            )?;
        }
        conn.execute("DELETE FROM checks WHERE name = ?1", params![check])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "check_renames_tests.rs"]
mod tests;
