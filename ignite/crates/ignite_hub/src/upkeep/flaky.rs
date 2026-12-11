//! An ordinary flake with a known command quarantines its check and joins the pending
//! investigation batch.
//! Always-set checks stay on. When several checks flake in one command, or many fail on its first
//! try, every check in that command stays on, and the machine gets a separate ticket once that
//! has happened in several commands within a day. A flake whose
//! failed try was ended by a signal or a cancellation is kept but counts toward nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use ignite_core::config::Rules;
use ignite_core::pins::machine_label;
use ignite_core::protocol::hub::FlakyEvidence;
use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_store::Result;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::check_state;
use ignite_store::hub::checks;
use ignite_store::hub::{flaky_triage, meta};

use super::filing::{self, Filed, Filing, UPKEEP};
use super::invalid_checks::{self, Remedy, RemedyOutcome};
use super::regressions::OUTPUT_LINES;
use super::signature::Signature;
use super::{machines, tail};

/// The `meta` key under which [`handle`] keeps [`checks::pending_flakes_mark`] as of the last
/// pass that handled every pending flake.
pub(super) const MARK: &str = "upkeep.flaky_seen";

pub(super) fn recover_imported(conn: &mut Connection, now: Timestamp) -> Result<Vec<String>> {
    check_state::recover_imported_flakes(conn, UPKEEP.actor, UPKEEP.machine, now)
}

/// Files machine faults and always-set flakes first, then adds ordinary flakes to the batch.
pub(super) fn handle(
    conn: &mut Connection,
    rules: &Rules,
    now: Timestamp,
) -> Result<RemedyOutcome> {
    // Most passes find no new flake. Two index reads say so, so the scans are skipped.
    let seen = checks::pending_flakes_mark(conn)?;
    if meta::mark(conn, MARK)?.as_deref() == Some(seen.as_str()) {
        return Ok(RemedyOutcome::default());
    }
    let mut outcome = RemedyOutcome {
        filed: machine_faults(conn, now)?,
        ..RemedyOutcome::default()
    };
    let mut by_check: BTreeMap<&str, Vec<&FlakyEvidence>> = BTreeMap::new();
    let pending = checks::pending_flakes(conn)?;
    for evidence in &pending {
        by_check
            .entry(evidence.check.as_str())
            .or_default()
            .push(evidence);
    }
    for (check, records) in by_check {
        if let Some(first) = records.iter().find(|record| record.always) {
            let remedy = Remedy {
                check,
                category: "flaky-always",
                evidence: reference(first),
                failure: quote(first),
                keep_on: true,
            };
            invalid_checks::file(conn, &remedy, &mut outcome, now, |tx, ticket| {
                acknowledge(tx, ticket, records.iter().copied())
            })?;
        }
    }
    ordinary_batch(conn, rules, &mut outcome, now)?;
    // Saved only after everything pending was handled. This pass's own filings change the mark,
    // so the next pass reads once more and then saves the settled one.
    meta::set_mark(conn, MARK, &seen)?;
    Ok(outcome)
}

fn ordinary_batch(
    conn: &mut Connection,
    rules: &Rules,
    outcome: &mut RemedyOutcome,
    now: Timestamp,
) -> Result<()> {
    // The scan reads before the write lock is taken, so the lock is held only for the writes.
    // A flake reported after the read stays unacknowledged and is handled on the next pass.
    // Summarize, acknowledge and quarantine under one write lock. Approval and other report
    // writers then see either the entire new scope or the previous one.
    let pending = checks::pending_flakes(conn)?;
    let always: BTreeSet<_> = pending
        .iter()
        .filter(|e| e.always)
        .map(|e| &e.check)
        .collect();
    let pending: Vec<_> = pending
        .iter()
        .filter(|e| !always.contains(&e.check))
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let mut tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let pending = absorb_into_open_tickets(&mut tx, pending, now)?;
    let Some(first) = pending.first() else {
        tx.commit()?;
        return Ok(());
    };
    let names: BTreeSet<_> = pending.iter().map(|e| e.check.as_str()).collect();
    let filed = filing::file_pending_batch(
        &mut tx,
        Filing {
            signature: Signature::of_subject("ordinary checks", flaky_triage::CATEGORY),
            evidence: reference(first),
            fields: TicketFields {
                title: Some("Investigate flaky checks".to_owned()),
                ticket_type: Some(TicketType::Bug),
                priority: Some(3),
                labels: Some(vec!["flaky".to_owned()]),
                metadata: Some([(filing::CHECKS_KEY.to_owned(), serde_json::json!(names))].into()),
                ..TicketFields::default()
            },
            deps: Vec::new(),
            released: false,
            person: false,
        },
        now,
        |tx, ticket| {
            let previous = ticket
                .map(|id| checks::filed_flakes(tx, id))
                .transpose()?
                .unwrap_or_default();
            Ok(batch_summary(
                previous.iter().chain(pending.iter().copied()),
            ))
        },
    )?;
    acknowledge(&tx, &filed.ticket, pending.iter().copied())?;
    let mut switched_off = Vec::new();
    for check in names {
        if !rules.is_protected(check) && invalid_checks::quarantine(&tx, check)? {
            switched_off.push(check.to_owned());
        }
    }
    tx.commit()?;
    outcome.switched_off.extend(switched_off);
    outcome.filed.push(filed);
    Ok(())
}

/// Adds the flakes of checks that an open ticket already covers to that ticket as one comment
/// each, marks them filed, and returns the rest. Without this, a check that flakes again while
/// its ticket is open would get a second ticket that repeats the first.
fn absorb_into_open_tickets<'a>(
    tx: &mut Transaction<'_>,
    pending: Vec<&'a FlakyEvidence>,
    now: Timestamp,
) -> Result<Vec<&'a FlakyEvidence>> {
    let mut covering: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut absorbed: BTreeMap<String, Vec<&FlakyEvidence>> = BTreeMap::new();
    let mut rest = Vec::new();
    for evidence in pending {
        let slot = if let Some(slot) = covering.get(&evidence.check) {
            slot.clone()
        } else {
            let found = flaky_triage::covering_ticket(tx, &evidence.check)?;
            covering.insert(evidence.check.clone(), found.clone());
            found
        };
        match slot {
            Some(ticket) => absorbed.entry(ticket).or_default().push(evidence),
            None => rest.push(evidence),
        }
    }
    for (ticket, records) in absorbed {
        let request = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Comment {
                id: ticket.clone(),
                text: batch_summary(records.iter().copied()),
            }],
        };
        match batch::apply_automatic_in(tx, &request, UPKEEP.actor, UPKEEP.machine, now)? {
            BatchOutcome::Applied(_) => {}
            BatchOutcome::Conflict(conflict) => {
                return Err(ignite_store::StoreError::Invalid(format!(
                    "commenting flakes on {ticket}: {conflict:?}"
                )));
            }
        }
        acknowledge(tx, &ticket, records.iter().copied())?;
    }
    Ok(rest)
}

fn acknowledge<'a>(
    conn: &Connection,
    ticket: &str,
    records: impl IntoIterator<Item = &'a FlakyEvidence>,
) -> Result<()> {
    let mut update = conn.prepare_cached(
        "UPDATE flaky SET filed = ?4
         WHERE check_name = ?1 AND hash = ?2 AND commit_sha = ?3 AND filed IS NULL",
    )?;
    for report in records {
        update.execute(params![
            report.check.as_str(),
            report.hash.as_str(),
            report.commit.as_str(),
            ticket
        ])?;
    }
    Ok(())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Cluster<'a> {
    Command(&'a str),
    Legacy {
        machine: &'a str,
        commit: &'a str,
        at: Timestamp,
        hash: &'a str,
    },
}

fn batch_summary<'a>(records: impl Iterator<Item = &'a FlakyEvidence>) -> String {
    let mut clusters: BTreeMap<Cluster<'_>, Vec<&FlakyEvidence>> = BTreeMap::new();
    for report in records {
        let cluster = if report.command.is_empty() {
            Cluster::Legacy {
                machine: report.machine.as_str(),
                commit: report.commit.as_str(),
                at: report.at,
                hash: report.hash.as_str(),
            }
        } else {
            Cluster::Command(&report.command)
        };
        clusters.entry(cluster).or_default().push(report);
    }
    let mut body = String::from(
        "These checks failed and then passed on the same inputs. Run `ignite flaky evidence <this ticket>` \
         for every saved report and its output. Use `ignite flaky list` to see each check's current state.\n\n\
         Compare each cluster with current staging. Matching legacy records without a command ID \
         are leads to investigate. Record the disposition of every cluster on this ticket, \
         including evidence that remains unresolved. File one repair ticket per distinct actionable \
         cause and link it here. In `ignite ticket batch`, label each repair `flaky` and set its \
         `ignite_checks` metadata to the checks it will fix so its close records their outcomes. \
         Follow `ignite guide flaky-checks` for the repair and re-enable checks individually after the fix.",
    );
    for (cluster, reports) in clusters {
        let names: BTreeSet<_> = reports.iter().map(|e| e.check.as_str()).collect();
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        let first = reports[0];
        let _ = match cluster {
            Cluster::Command(command) => write!(
                body,
                "\n\n- Command `{command}` on {} at {} (commit {}). Checks: {names}.",
                first.machine, first.at, first.commit
            ),
            Cluster::Legacy {
                machine,
                commit,
                at,
                hash,
            } => write!(
                body,
                "\n\n- Legacy evidence on {machine} at {at} (commit {commit}, input {hash}). Checks: {names}."
            ),
        };
        if let Some(evidence) = reports.iter().find(|e| !e.output.trim().is_empty()) {
            let _ = write!(
                body,
                "\n\n  Output from {} (last {OUTPUT_LINES} lines):\n\n",
                evidence.check
            );
            for line in tail(&evidence.output, OUTPUT_LINES).lines() {
                let _ = writeln!(body, "      {line}");
            }
        }
    }
    body
}

fn reference(report: &FlakyEvidence) -> String {
    format!("{}@{}:{}", report.check, report.commit, report.hash)
}

/// How many separate commands on one machine must each have many checks flake at once, within
/// [`MACHINE_FAULT_WINDOW_SECONDS`], before the machine gets a ticket.
///
/// Until 2026-12 one such command filed a ticket. Workers closed three of them in a row with
/// nothing to fix: twice ten renderer checks on one machine failed within 20 ms and passed on
/// the retry in the same command, a graphics device failure that 300 stress runs never showed
/// again, and once the cause, a full disk, had already been repaired under another ticket. The
/// retry had already given every check its right result, so a single burst leaves a worker
/// nothing to do. The burst's records still count toward nothing (see
/// [`checks::not_machine_fault`]). A machine that keeps needing such retries is the fault
/// worth a ticket.
pub(super) const MACHINE_FAULT_COMMANDS: usize = 3;

/// The span in which [`MACHINE_FAULT_COMMANDS`] bursts must come. A burst older than this that
/// was never filed is left as history.
pub(super) const MACHINE_FAULT_WINDOW_SECONDS: f64 = 86_400.0;

/// One P1 ticket per machine on which [`MACHINE_FAULT_COMMANDS`] or more commands, each started
/// within the last [`MACHINE_FAULT_WINDOW_SECONDS`], had [`checks::MACHINE_FAULT_CHECKS`] or more
/// checks flake or fail on the first try, and whose records have no ticket yet. Interrupted
/// records take no part. Repeats on the same machine comment on its open ticket.
fn machine_faults(conn: &mut Connection, now: Timestamp) -> Result<Vec<Filed>> {
    let since = now.plus_seconds(-MACHINE_FAULT_WINDOW_SECONDS).to_string();
    let mut by_machine: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let mut select = conn.prepare(&format!(
            "SELECT MIN(machine), command FROM flaky WHERE command != '' AND interrupted = 0
             GROUP BY command
             HAVING ({}) AND COUNT(*) > COUNT(filed) AND MIN(at) >= ?1
             ORDER BY MIN(at)",
            checks::machine_fault_having()
        ))?;
        let rows = select.query_map([&since], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (machine, command) = row?;
            by_machine.entry(machine).or_default().push(command);
        }
    }
    let mut filed = Vec::new();
    for (machine, commands) in by_machine {
        if commands.len() < MACHINE_FAULT_COMMANDS {
            continue;
        }
        let name = machines::name(conn, &machine)?;
        let mut all_names = BTreeSet::new();
        let mut lines = String::new();
        let mut newest = None;
        for command in &commands {
            let records = checks::command_flakes(conn, command)?;
            let Some(first) = records.first() else {
                continue;
            };
            let names: BTreeSet<&str> = records
                .iter()
                .filter(|e| !e.interrupted)
                .map(|e| e.check.as_str())
                .collect();
            let first_try_failures = records
                .iter()
                .filter(|e| !e.interrupted)
                .map(|e| e.failed_in_command as usize)
                .max()
                .unwrap_or(0)
                .max(names.len());
            let _ = write!(
                lines,
                "\n- Command `{command}` at {} (commit {}): {first_try_failures} checks failed \
                 on the first try and {} passed on the retry: {}.",
                first.at,
                first.commit,
                names.len(),
                names.iter().copied().collect::<Vec<_>>().join(", ")
            );
            all_names.extend(names.into_iter().map(str::to_owned));
            newest = Some(first.output.clone());
        }
        let body = format!(
            "In {} separate commands on {name} ({machine}) within {} hours, many checks failed \
             and then passed at once on the same inputs. One such command can be a passing \
             hiccup that its retry already repaired; this many in a day point at the machine \
             or its build, such as a full disk, a failing graphics device or a stuck browser \
             page. None of these records counts toward switching a check off. Look for what \
             the commands share before closing this as transient.\n{lines}\n\noutput of the \
             newest command (last {OUTPUT_LINES} lines):\n{}",
            commands.len(),
            MACHINE_FAULT_WINDOW_SECONDS / 3600.0,
            tail(newest.as_deref().unwrap_or(""), OUTPUT_LINES)
        );
        let names: Vec<String> = all_names.into_iter().collect();
        let filing = Filing {
            signature: Signature::of_subject(&machine, flaky_triage::MACHINE_CATEGORY),
            evidence: commands.last().cloned().unwrap_or_default(),
            fields: TicketFields {
                title: Some(format!(
                    "Many checks flaked at once, again and again, on {name}"
                )),
                body: Some(body),
                ticket_type: Some(TicketType::Bug),
                priority: Some(1),
                labels: Some(vec!["machine".to_owned(), machine_label(&name)]),
                metadata: Some([(filing::CHECKS_KEY.to_owned(), serde_json::json!(names))].into()),
                ..TicketFields::default()
            },
            deps: Vec::new(),
            released: false,
            person: false,
        };
        let one = filing::file(conn, UPKEEP, &filing, now)?;
        for command in &commands {
            conn.execute(
                "UPDATE flaky SET filed = ?2 WHERE command = ?1 AND filed IS NULL",
                params![command, one.ticket],
            )?;
        }
        filed.push(one);
    }
    Ok(filed)
}

/// Where and when the check flaked, followed by the failed command's output.
fn quote(report: &FlakyEvidence) -> String {
    let output = if report.output.is_empty() {
        "(no output was reported)".to_owned()
    } else {
        tail(&report.output, OUTPUT_LINES)
    };
    format!(
        "The check failed and then passed on the same inputs on {} at commit {} on machine {} \
         (input hash {}). Output of the failed run (last {OUTPUT_LINES} lines):\n{output}",
        report.at, report.commit, report.machine, report.hash
    )
}
