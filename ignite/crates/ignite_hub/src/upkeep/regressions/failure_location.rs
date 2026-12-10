//! Whether a regression's check fails at a new place after a fix, which means the fix worked
//! and something else broke the check.

use rusqlite::{Connection, OptionalExtension, params};

use ignite_core::protocol::tickets::Ticket;
use ignite_store::Result;

/// The ticket metadata key that lists the commits of fixes after which the check failed at a
/// different place. Those fixes did not fail, so `regression_stalls` does not count them.
pub(crate) const MOVED_FIXES_KEY: &str = "ignite_regression_moved_fixes";

/// The place a failure's output names: the rest of the first line of the form
/// `<check> failed at <file>:<line>`, which the check runner appends to the saved output of
/// a failed check, without the colon that ends it. `None` when no line names a place.
pub(crate) fn of(output: &str) -> Option<&str> {
    output.lines().find_map(|line| {
        let (_, at) = line.split_once(" failed at ")?;
        let at = at.trim().trim_end_matches(':').trim();
        (!at.is_empty()).then_some(at)
    })
}

/// The metadata that records the fix `ticket` last landed as one after which the check failed at
/// a different place than `check` failed at before, or `None` when the places match, either is
/// unknown, or no fix landed. The stored output is that of the failure before this report.
pub(super) fn moved_fixes(
    conn: &Connection,
    ticket: &Ticket,
    check: &str,
    new_output: &str,
) -> Result<Option<Vec<String>>> {
    let stored: Option<Option<String>> = conn
        .query_row(
            "SELECT failure_output FROM regressions WHERE check_name = ?1",
            params![check],
            |row| row.get(0),
        )
        .optional()?;
    let (Some(old), Some(new)) = (stored.flatten(), of(new_output)) else {
        return Ok(None);
    };
    let Some(old) = of(&old) else {
        return Ok(None);
    };
    let Some(fix) = ticket.landed.as_ref().and_then(|work| work.commits.last()) else {
        return Ok(None);
    };
    if old == new {
        return Ok(None);
    }
    let mut fixes = moved(ticket);
    if !fixes.iter().any(|known| known == fix.as_str()) {
        fixes.push(fix.to_string());
    }
    Ok(Some(fixes))
}

fn moved(ticket: &Ticket) -> Vec<String> {
    ticket
        .metadata
        .get(MOVED_FIXES_KEY)
        .and_then(|value| value.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::of;

    #[test]
    fn the_first_failed_at_line_names_the_place() {
        let output = "noise\npyre:tools failed at tools/tests/a.py:212:\nmsg\nx failed at b.py:1";
        assert_eq!(of(output), Some("tools/tests/a.py:212"));
        assert_eq!(of("unit:b failed at src/a.py:3\n"), Some("src/a.py:3"));
        assert_eq!(of("unit:b failed\nmessage"), None);
    }
}
