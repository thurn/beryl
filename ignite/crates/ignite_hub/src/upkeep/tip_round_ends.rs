//! The section of the master-lag and freeze tickets that names each machine whose last tip
//! rounds ended without a verdict.
//!
//! On 2026-12-09 every macOS tip round on one machine ended for 90 minutes with "conflict: no
//! landing tree became available for the check run", because another run held the landing trees.
//! The master-lag worker saw a live round in `ignite status`, wrote that the tip loop was alive,
//! and released the ticket for two hours. The tickets listed failed tips but said nothing about
//! rounds that ended without a verdict, which the heartbeat did not carry either.

use std::fmt::Write as _;

use rusqlite::Connection;

use ignite_store::Result;
use ignite_store::hub::tip_rounds;

/// One line per machine whose last [`ignite_core::tipround::ENDS_REPORTED`] or more rounds
/// ended without a verdict, under a heading and followed by a blank line; empty when there is
/// none.
pub(super) fn note(conn: &Connection) -> Result<String> {
    let machines: Vec<_> = tip_rounds::without_verdict(conn)?
        .into_iter()
        .filter(|(_, rounds)| rounds.reported())
        .collect();
    if machines.is_empty() {
        return Ok(String::new());
    }
    let mut note = String::from(
        "Tip rounds that ended without a verdict verified nothing, although the machine's tip \
         loop looks alive in `ignite status` each time it starts the next round:\n\n",
    );
    for (machine, rounds) in &machines {
        let _ = writeln!(note, "- {}", rounds.line(machine));
    }
    note.push('\n');
    Ok(note)
}
