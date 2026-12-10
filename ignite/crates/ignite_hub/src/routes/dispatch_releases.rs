//! Counting releases in `POST /release`, and holding back a ticket that different sessions
//! released (see `ignite_store::hub::releases`).
//!
//! A release is counted when it came from a worker giving up or from Ignite taking the ticket
//! back (`ReleaseCause::counts`) and names nothing the ticket needs. A release with `needs`
//! sends the ticket to a person, an operating system or a machine, so the next worker who is
//! offered it does not meet the same obstacle. A justiciar ticket is never counted, because
//! holding back an emergency would stop the work that ends it. Nor is a ticket that is
//! deferred to a later time when it is released: its worker found it was waiting on a clock
//! (a block ticket of a model trial whose pairs are still running, say), deferred it and gave
//! it back, and the next worker meets no obstacle once the deferral ends. The same holds for a
//! ticket with an open dependency: its worker found the work cannot start until the blocking
//! ticket closes, so a later worker meets no obstacle once it does.
//! A release after a landings-only emergency refused the landing carries its own cause. The
//! saved work waits for an allowance to land or for the freeze to end. A release after the
//! hub moved the ticket's landing to a faster machine is not counted either, and its saved work
//! is a landing retry too. A release with `--hold-until` is not counted: the worker was told to
//! pause, and the hold keeps the ticket from the pool until it ends (see
//! `crate::upkeep::freeze_holds`). Nor is a release from a machine or provider that the
//! ticket's `machine:` or `provider:` pin excludes: dispatch sent it to the wrong worker, and
//! the worker it is pinned to does not meet that obstacle. In December 2026 the hub dropped a
//! `machine:cloud` pin and sent a cloud-only ticket to two workers on a fleet machine; each gave
//! it back within a minute, and the two releases held the ticket back and filed a justiciar.

use std::collections::BTreeMap;

use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::Value;

use ignite_core::config::Os;

use ignite_core::dispatch::JUSTICIAR;
use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::pins::machine_label;
use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
use ignite_core::protocol::hub::{LastHolder, Release, ReleaseCause};
use ignite_core::protocol::tickets::{Operation, Status, Ticket, TicketFields};
use ignite_core::time::Timestamp;
use ignite_store::StoreError;
use ignite_store::hub::releases::{self, Releases};
use ignite_store::hub::{emergency, pins, tickets};

use super::landing_move::LANDING_MOVED;
use super::{
    Answer, Response, SAVED_BRANCH, SAVED_FILES, apply_in, done, failure, holds, load, set_columns,
    sql_failure, store_failure,
};
use super::{CLOUD_MACHINE, CLOUD_MACHINE_PREFIX};
use crate::upkeep::freeze_holds::{self, Held};
use crate::upkeep::{freeze, justiciar, last_holder, regressions};

/// The ticket's saved work was released after the daemon refused its landing.
pub(super) const LANDING_RETRY: &str = "landing_retry";

pub(super) fn landing_freeze(
    conn: &Connection,
    now: Timestamp,
) -> Result<Option<Emergency>, StoreError> {
    Ok(emergency::in_force(conn, now)?.filter(|e| e.scope == EmergencyScope::Landings))
}

pub(super) fn is_landing_retry(ticket: &Ticket) -> bool {
    ticket.metadata.get(LANDING_RETRY) == Some(&Value::Bool(true))
}

/// Whether the ticket's landing moved away from `machine` (see `dispatch_landing_move.rs`), so
/// that a release from it gives the saved work back to land on a faster machine.
fn moved_from(ticket: &Ticket, machine: &MachineId) -> bool {
    ticket.metadata.get(LANDING_MOVED).and_then(Value::as_str) == Some(machine.as_str())
}

pub(super) fn landing_retry_blocked(ticket: &Ticket, freeze: Option<&Emergency>) -> bool {
    is_landing_retry(ticket) && freeze.is_some_and(|e| !e.allows(&ticket.id, "land"))
}

pub(super) fn route(conn: &mut Connection, request: &super::Request, now: Timestamp) -> Answer {
    let mut parsed: Release = super::body(request)?;
    if (request.path == "/release/recover") != parsed.recovery.is_some() {
        return Err(failure(
            400,
            "a claim version is required on /release/recover",
        ));
    }
    super::same_machine(request, &parsed.machine)?;
    parsed.ticket = super::canonical(conn, &parsed.ticket)?;
    release(conn, &parsed, now)
}

/// Gives a ticket back to the queue with the note as a comment, records the branch its work was
/// saved to and, with `needs`, records what it needs: `person` labels it `needs:person`, which
/// sets it aside for a person; an operating system sets the system it needs; a machine's name
/// pins the ticket to that machine. A session may also give back a
/// reservation it has not claimed yet. A ticket released by different sessions is held back
/// for a justiciar (see `dispatch_releases.rs`).
pub(super) fn release(conn: &mut Connection, release: &Release, now: Timestamp) -> Answer {
    let id = release.ticket.as_str();
    let mut tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_failure)?;
    let ticket = load(&tx, id)?;
    verify_recovery(&ticket, release)?;
    let awaiting_tip = release.cause == ReleaseCause::AwaitTip;
    if !awaiting_tip && ticket.assignee.as_deref() != Some(release.session.as_str()) {
        let dropped = tx
            .execute(
                "DELETE FROM reservations WHERE ticket = ?1 AND session = ?2",
                params![id, release.session.as_str()],
            )
            .map_err(sql_failure)?;
        if dropped > 0 {
            if ticket.assignee.is_none()
                && let Some(passing) =
                    regressions::passing(&tx, &ticket).map_err(|e| store_failure(&e))?
            {
                passing
                    .close(&mut tx, &ticket, now)
                    .map_err(|e| store_failure(&e))?;
            }
            tx.commit().map_err(sql_failure)?;
            return Ok(done());
        }
    }
    holds(&ticket, &release.session)?;
    if awaiting_tip && (release.needs.is_some() || release.reason.trim().is_empty()) {
        return Err(failure(
            400,
            "--await-tip needs a note and cannot be used with --needs",
        ));
    }
    if awaiting_tip && release.hold.is_some() {
        return Err(failure(400, "--hold-until cannot be used with --await-tip"));
    }
    let held =
        freeze_holds::begin(&tx, &ticket, release.hold, now).map_err(|e| failure(400, &e))?;
    freeze::release_recovery(&tx, &ticket.id, awaiting_tip, now).map_err(|error| match error {
        StoreError::Rejected(reason) => failure(409, &reason),
        other => store_failure(&other),
    })?;
    let note = if awaiting_tip {
        "Parked for tip verification"
    } else {
        "Released"
    };
    let mut text = format!("{note}: {}", release.reason);
    if let Some(hold) = Held::describe(held, release.hold) {
        text = format!("{text}\n\n{hold}");
    }
    let counted =
        counted(&tx, &ticket, release, held.is_some(), now).map_err(|e| store_failure(&e))?;
    let holder = continued_by(&tx, &ticket, release, counted).map_err(|e| store_failure(&e))?;
    let mut ops = vec![
        release_update(&tx, &ticket, release, held, now)?,
        Operation::Comment {
            id: id.to_owned(),
            text,
        },
    ];
    ops.extend(last_holder::update(&ticket, holder.as_ref()));
    apply_in(&mut tx, ops, &release.session, &release.machine, now)?;
    let cleared = ["session", "tree", "machine", "claimed_at", "provider"]
        .map(|column| (column, Value::Null));
    set_columns(&tx, id, release.session.as_str(), &cleared, now).map_err(|e| store_failure(&e))?;
    free_worker(
        &tx,
        &release.machine,
        &release.session,
        None,
        release.recovery.as_ref().map(|_| &release.ticket),
    )?;
    let held_back =
        if let Some(passing) = regressions::passing(&tx, &ticket).map_err(|e| store_failure(&e))? {
            passing
                .close(&mut tx, &ticket, now)
                .map_err(|e| store_failure(&e))?;
            None
        } else if counted {
            record(&tx, &ticket, release, now).map_err(|e| store_failure(&e))?
        } else {
            None
        };
    tx.commit().map_err(sql_failure)?;
    if let Some(releases) = held_back {
        file_after(conn, &ticket, &releases, now);
    }
    Ok(done())
}

/// Returns the ticket to the queue with the saved work, any requested pin and any hold.
fn release_update(
    conn: &Connection,
    ticket: &Ticket,
    release: &Release,
    held: Option<Held>,
    now: Timestamp,
) -> Result<Operation, super::Response> {
    let mut set = TicketFields {
        status: Some(Status::Open),
        assignee: Some(None),
        defer_until: held.map(|held| Some(held.until)),
        ..TicketFields::default()
    };
    let mut add_labels = Vec::new();
    let mut remove_labels = Vec::new();
    match release.needs.as_deref().map(str::trim) {
        None => {}
        Some("person") => add_labels.push("needs:person".to_owned()),
        // The daemon checked the name against `[capabilities]` and sends it as the label.
        Some(label) if label.starts_with(ignite_core::needs::NEEDS_PREFIX) => {
            add_labels.push(label.to_owned());
        }
        Some(needs) => {
            if let Ok(os) = serde_json::from_value::<Os>(Value::String(needs.to_owned())) {
                set.needs_os = Some(Some(os));
            } else {
                if needs.is_empty()
                    || !needs
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
                {
                    return Err(failure(
                        400,
                        "write a machine name, an operating system or person",
                    ));
                }
                let label = machine_label(needs);
                remove_labels.extend(
                    ticket
                        .labels
                        .iter()
                        .filter(|old| old.starts_with("machine:") && **old != label)
                        .cloned(),
                );
                add_labels.push(label);
            }
        }
    }
    let (mut set_meta, mut unset_meta) = saved_work_metadata(ticket, release);
    let (mark, unmark) = freeze_holds::metadata(ticket, held);
    set_meta.extend(mark);
    unset_meta.extend(unmark);
    // A fleet release refreshes the ref even when its snapshot contributes no commits.
    // Without a commit count, the old and new ref metadata are the only evidence we have.
    let no_work = release.saved_commits.map_or_else(
        || release.branch.is_none() && !ticket.metadata.contains_key(SAVED_BRANCH),
        |commits| commits == 0,
    );
    let diagnosis = if release.cause == ReleaseCause::GaveUp
        && release.needs.is_none()
        && no_work
        && !release.reason.trim().is_empty()
    {
        justiciar::diagnose_release(conn, ticket, now).map_err(|e| store_failure(&e))?
    } else {
        None
    };
    if let Some(diagnosis) = diagnosis {
        set_meta.insert(justiciar::DIAGNOSIS_KEY.to_owned(), diagnosis);
    } else if ticket.metadata.contains_key(justiciar::DIAGNOSIS_KEY) {
        unset_meta.push(justiciar::DIAGNOSIS_KEY.to_owned());
    }
    Ok(Operation::Update {
        id: ticket.id.to_string(),
        set: Some(set),
        add_labels,
        remove_labels,
        set_meta,
        unset_meta,
    })
}

/// An old recovery request must never release a new claim or change its saved work.
fn verify_recovery(ticket: &Ticket, release: &Release) -> Result<(), super::Response> {
    if let Some(recovery) = &release.recovery
        && !recovery.matches_claim(ticket, &release.machine, &release.session)
    {
        return Err(super::conflict(
            &format!("The claim of {} changed before recovery", ticket.id),
            Some(ticket),
        ));
    }
    Ok(())
}

/// Marks the worker idle with no ticket, and remembers the files its ticket touched.
/// A recovery leaves a worker row that now reports a different ticket alone.
pub(super) fn free_worker(
    conn: &Connection,
    machine: &MachineId,
    session: &SessionId,
    files: Option<&[String]>,
    ticket: Option<&TicketId>,
) -> Result<(), Response> {
    let files = files.map(|files| serde_json::to_string(files).unwrap_or_else(|_| "[]".to_owned()));
    conn.execute(
        "UPDATE workers SET ticket = NULL, state = 'idle', files = COALESCE(?3, files)
         WHERE machine = ?1 AND session = ?2 AND (?4 IS NULL OR ticket = ?4)",
        params![
            machine.as_str(),
            session.as_str(),
            files,
            ticket.map(TicketId::as_str)
        ],
    )
    .map_err(sql_failure)?;
    Ok(())
}

/// Records the saved branch, the files it changes, and whether its worker tried to land during a
/// freeze. A release that saved a branch but sent no files (an older daemon, or a cloud session
/// taken back by the hub) keeps the files an earlier release recorded: the new branch continues
/// from that work, and keeping them can only send the ticket to a fleet machine.
fn saved_work_metadata(
    ticket: &Ticket,
    release: &Release,
) -> (BTreeMap<String, Value>, Vec<String>) {
    let mut set_meta: BTreeMap<_, _> = release
        .branch
        .iter()
        .map(|branch| (SAVED_BRANCH.to_owned(), Value::from(branch.as_str())))
        .collect();
    if release.branch.is_some() && !release.files.is_empty() {
        set_meta.insert(SAVED_FILES.to_owned(), Value::from(release.files.clone()));
    }
    let mut unset_meta = Vec::new();
    let refused =
        release.cause == ReleaseCause::LandingFreeze || moved_from(ticket, &release.machine);
    if refused && release.branch.is_some() {
        set_meta.insert(LANDING_RETRY.to_owned(), Value::Bool(true));
    } else if ticket.metadata.contains_key(LANDING_RETRY) {
        unset_meta.push(LANDING_RETRY.to_owned());
    }
    if ticket.metadata.contains_key(LANDING_MOVED) {
        unset_meta.push(LANDING_MOVED.to_owned());
    }
    (set_meta, unset_meta)
}

/// Whether the release counts against the ticket. It is read before the release is applied.
fn counted(
    tx: &Connection,
    ticket: &Ticket,
    release: &Release,
    holds: bool,
    now: Timestamp,
) -> Result<bool, StoreError> {
    // A worker told to release because its landing moved to a faster machine met no obstacle.
    if !release.cause.counts()
        || holds
        || moved_from(ticket, &release.machine)
        || misrouted(tx, ticket, release)?
    {
        return Ok(false);
    }
    let waiting = ticket.defer_until.is_some_and(|until| until > now);
    // Rule 1 is the ticket's own state, which is in progress while it is released, so only the
    // later rules (a dependency that has not closed) mean it is waiting on another ticket.
    let blocked = tickets::readiness(tx, std::slice::from_ref(ticket), now)?
        .remove(0)
        .iter()
        .any(|blocker| blocker.rule != 1);
    Ok(release.needs.is_none()
        && !waiting
        && !blocked
        && !ticket.labels.iter().any(|label| label == JUSTICIAR))
}

/// Records a counted release in the release's transaction, and returns the ticket's releases
/// when it is now held back, for [`file_after`] once the transaction commits.
fn record(
    tx: &Connection,
    ticket: &Ticket,
    release: &Release,
    now: Timestamp,
) -> Result<Option<Releases>, StoreError> {
    let releases = releases::record(
        tx,
        ticket.id.as_str(),
        release.session.as_str(),
        release.cause,
        &release.reason,
        now,
    )?;
    Ok(releases.held_back().then_some(releases))
}

/// The session to continue when the ticket is offered again (see `upkeep::last_holder`), or
/// `None`. A release that counts against the ticket, or that sends it to a person, a system or
/// a machine, or away from a machine that dispatch should not have sent it to or whose landing
/// moved, is better worked by a fresh session elsewhere.
fn continued_by(
    tx: &Connection,
    ticket: &Ticket,
    release: &Release,
    counted: bool,
) -> Result<Option<LastHolder>, StoreError> {
    if counted
        || !release.cause.continuable()
        || release.needs.is_some()
        || moved_from(ticket, &release.machine)
        || misrouted(tx, ticket, release)?
    {
        return Ok(None);
    }
    last_holder::holding(tx, ticket, &release.session, &release.machine)
}

/// Whether the releasing worker's machine or provider is one the ticket's pins exclude. A cloud
/// session's machine is `cloud-<session>`, which the `machine:cloud` pin names as `cloud`.
fn misrouted(tx: &Connection, ticket: &Ticket, release: &Release) -> Result<bool, StoreError> {
    let pins = pins::of(tx, ticket.id.as_str())?;
    let machine = release.machine.as_str();
    let name = if machine.starts_with(CLOUD_MACHINE_PREFIX) {
        CLOUD_MACHINE.to_owned()
    } else {
        crate::upkeep::machines::name(tx, machine)?
    };
    let provider = ignite_core::protocol::tickets::cli_provider(&release.session);
    Ok(!pins.admits_machine(&name) || provider.is_some_and(|p| !pins.admits_provider(p)))
}

/// Files or comments on the justiciar ticket for a ticket that is held back. The release has
/// already committed, so a failure here is logged and leaves the ticket held back: it is not
/// offered either way, and the next release of it files again.
fn file_after(conn: &mut Connection, ticket: &Ticket, releases: &Releases, now: Timestamp) {
    let filed = crate::upkeep::justiciar::released_repeatedly(
        conn,
        ticket.id.as_str(),
        &ticket.title,
        releases,
        now,
    );
    if let Err(error) = filed {
        eprintln!(
            "ignite-hub: {} is held back after repeated releases, but its justiciar ticket was \
             not filed: {error}",
            ticket.id
        );
    }
}

#[cfg(test)]
#[path = "dispatch_release_hold_tests.rs"]
mod hold_tests;
