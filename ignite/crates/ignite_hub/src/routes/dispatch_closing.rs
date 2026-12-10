//! Ticket changes shared by landing and closing.

use std::collections::BTreeMap;

use ignite_core::protocol::tickets::{
    CULPRIT_AFFINITY_KEY, LandedWork, Operation, REVERTED_KEY, Status, Ticket, TicketFields,
};

use rusqlite::Transaction;
use serde_json::json;

use ignite_core::ids::CheckName;
use ignite_core::protocol::hub::{CheckState, Landed, LandedReply};
use ignite_core::time::Timestamp;
use ignite_store::hub::check_state::{self, Switch};
use ignite_store::hub::fix_outcomes::LandingFix;
use ignite_store::hub::retirements::{self, Retirement};
use ignite_store::hub::{findings, fleet, tips};

use super::{Response, SAVED_BRANCH, SAVED_FILES, apply_in, load, queue, store_failure};
use crate::upkeep::last_holder;

/// The operations that close `ticket` with `reason` and forget its saved branch, which the
/// closing session deletes from the remote.
pub(super) fn closing(ticket: &Ticket, reason: &str) -> Vec<Operation> {
    let mut ops = forgetting(ticket);
    ops.push(Operation::Close {
        id: ticket.id.as_str().to_owned(),
        reason: reason.to_owned(),
        include_ready: false,
    });
    ops
}

/// The operations that land `work` under a ticket whose stall has not ended
/// (`crate::upkeep::freeze::holds_open` or `crate::upkeep::justiciar::holds_open`): they forget
/// its saved branch as [`closing`] does, but release the ticket and say why instead of closing
/// it, so that the pool offers it again while `master` still does not move.
pub(super) fn held_open(ticket: &Ticket, work: &LandedWork, reason: &str) -> Vec<Operation> {
    released(
        ticket,
        work,
        &format!(
            "This ticket stays open, and was released, because {reason}. Upkeep closes it once \
             `master` catches up; until then the next worker continues from the mitigations \
             recorded here."
        ),
    )
}

/// The operations that land `work` under a regression ticket that still holds checks failing
/// at the landing's base as well (`Landed::still_failing`): the change neither broke nor fixed
/// them. They release the ticket instead of closing it, so that the pool offers it again for
/// those checks, and the fix already landed did not wait for them.
pub(super) fn partly_fixed(
    ticket: &Ticket,
    work: &LandedWork,
    failing: &[CheckName],
) -> Vec<Operation> {
    let names: Vec<&str> = failing.iter().map(CheckName::as_str).collect();
    released(
        ticket,
        work,
        &format!(
            "This ticket stays open, and was released, because these checks it holds still fail, \
             as they already did before this landing: {}. The next worker fixes them, or moves \
             each to the ticket of its own landing with `ignite ticket regression move`.",
            names.join(", ")
        ),
    )
}

/// The checks of `ticket`'s open regressions that are still switched off once the landing has
/// switched on those its gate passed ([`switch_on_fixed`] runs first). Nothing runs a
/// switched-off check, so if the ticket closed, no later tip could fail the check and reopen it,
/// and the check would stay off with nobody owning it.
///
/// The daemon refuses a landing whose ticket holds such a check before its gate starts, but a
/// check can be added to the ticket while the gate runs. On 2026-12-10 a hanging check was added
/// to a regression ticket and switched off about a minute before that ticket's landing for
/// another check pushed. The ticket closed, and the hang stayed switched off and unowned until a
/// justiciar noticed it an hour later.
fn unproven_off_checks(tx: &Transaction, ticket: &str) -> Result<Vec<String>, Response> {
    let fail = |e: ignite_store::StoreError| store_failure(&e);
    let mut off = Vec::new();
    for (check, holder) in tips::open_regressions(tx).map_err(fail)? {
        if holder == ticket
            && check_state::state(tx, &check).map_err(fail)? == Some(CheckState::Off)
        {
            off.push(check);
        }
    }
    Ok(off)
}

/// The operations that land `work` under a regression ticket that still holds switched-off
/// checks the landing's gate did not run ([`unproven_off_checks`]). They release the ticket
/// instead of closing it, so that the pool offers it again for those checks.
fn off_unproven(ticket: &Ticket, work: &LandedWork, off: &[String]) -> Vec<Operation> {
    released(
        ticket,
        work,
        &format!(
            "This ticket stays open, and was released, because it holds switched-off checks that \
             this landing's gate did not run, so nothing shows that they pass: {}. A check added \
             to the ticket while the landing was under way is one of these. The next worker \
             fixes them, or moves each to the ticket of its own landing with `ignite ticket \
             regression move`.",
            off.join(", ")
        ),
    )
}

/// The operations that forget `ticket`'s saved branch, as [`closing`] does, and release it with a
/// comment saying what landed and `why` it stays open.
fn released(ticket: &Ticket, work: &LandedWork, why: &str) -> Vec<Operation> {
    let id = ticket.id.as_str().to_owned();
    let mut ops = forgetting(ticket);
    ops.push(Operation::Update {
        id: id.clone(),
        set: Some(TicketFields {
            status: Some(Status::Open),
            assignee: Some(None),
            ..TicketFields::default()
        }),
        add_labels: Vec::new(),
        remove_labels: Vec::new(),
        set_meta: BTreeMap::new(),
        unset_meta: Vec::new(),
    });
    let commits: Vec<String> = work.commits.iter().map(ToString::to_string).collect();
    let commits = commits.join(", ");
    ops.push(Operation::Comment {
        id,
        text: format!("Landed {commits}. {why}"),
    });
    ops
}

/// The operations that forget `ticket`'s saved branch and its reverted mark, if it has them.
fn forgetting(ticket: &Ticket) -> Vec<Operation> {
    let mut ops = Vec::new();
    // A landing applies the work again after a tip round reverted it, so `reverted` is done.
    let reverted = ticket.metadata.contains_key(REVERTED_KEY);
    let stale: Vec<String> = [
        SAVED_BRANCH,
        SAVED_FILES,
        REVERTED_KEY,
        super::releasing::LANDING_RETRY,
        super::landing_move::LANDING_MOVED,
        crate::upkeep::justiciar::DIAGNOSIS_KEY,
    ]
    .into_iter()
    .chain(reverted.then_some(CULPRIT_AFFINITY_KEY))
    .filter(|key| ticket.metadata.contains_key(*key))
    .map(str::to_owned)
    .collect();
    if !stale.is_empty() {
        ops.push(Operation::Update {
            id: ticket.id.as_str().to_owned(),
            set: None,
            add_labels: Vec::new(),
            remove_labels: if reverted {
                crate::upkeep::culprit_affinity::added_label(ticket)
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            },
            set_meta: BTreeMap::new(),
            unset_meta: stale,
        });
    }
    ops
}

/// The answer to a repeat of a landing the hub already recorded, or `None` for a new landing.
/// A repeat returns the same reservation while it can still be used.
pub(super) fn repeat(
    tx: &Transaction,
    ticket: &Ticket,
    landed: &Landed,
    now: Timestamp,
) -> Result<Option<Response>, Response> {
    let id = landed.ticket.as_str();
    if ticket.status == Status::Closed && ticket.session.as_ref() == Some(&landed.session) {
        if ticket.landed.as_ref() != Some(&landed.work)
            || queue::chain_machine(tx, &landed.machine, now)
                .map_err(|e| store_failure(&e))?
                .is_none()
        {
            return Ok(Some(Response::json(
                200,
                &json!(LandedReply { next: None }),
            )));
        }
        let next = fleet::reservation_for_landing(
            tx,
            landed.machine.as_str(),
            landed.session.as_str(),
            id,
            now,
        )
        .map_err(|e| store_failure(&e))?;
        return Ok(Some(Response::json(200, &json!(LandedReply { next }))));
    }
    // A repeat of a landing that left its ticket open and released (`closing::held_open`,
    // `closing::partly_fixed`): the work is recorded and the ticket no longer has an assignee.
    if ticket.status != Status::Closed
        && ticket.assignee.is_none()
        && ticket.landed.as_ref() == Some(&landed.work)
    {
        return Ok(Some(Response::json(
            200,
            &json!(LandedReply { next: None }),
        )));
    }
    Ok(None)
}

/// Closes the landed ticket, unless it is the ticket of a landings freeze or a master-lag alert
/// whose stall has not ended, or a regression ticket that still holds checks failing at the
/// landing's base or switched-off checks its gate did not run: those stay open and are released
/// (`closing::held_open`, `closing::partly_fixed`, `closing::off_unproven`).
pub(super) fn settle(
    tx: &mut Transaction,
    landed: &Landed,
    now: Timestamp,
    fix: &LandingFix,
) -> Result<(), Response> {
    let id = landed.ticket.as_str();
    let hold_reason = if crate::upkeep::freeze::holds_open(tx, id).map_err(|e| store_failure(&e))? {
        Some("`master` still lacks a landing made before landings froze".to_owned())
    } else {
        crate::upkeep::justiciar::held_open_landing(tx, id)
            .map_err(|e| store_failure(&e))?
            .map(|landing| format!("`master` still lacks landing {landing}"))
    };
    let ticket = load(tx, id)?;
    let unproven = unproven_off_checks(tx, id)?;
    let mut ops = if let Some(reason) = hold_reason {
        held_open(&ticket, &landed.work, &reason)
    } else if !landed.still_failing.is_empty() {
        partly_fixed(&ticket, &landed.work, &landed.still_failing)
    } else if !unproven.is_empty() {
        off_unproven(&ticket, &landed.work, &unproven)
    } else {
        super::close_after_landing(tx, landed, now, fix)?;
        findings::close_ticket(tx, id, now).map_err(|e| store_failure(&e))?;
        return Ok(());
    };
    // The ticket stays open, so the session that landed it continues it when it is offered again.
    let holder = last_holder::holding(tx, &ticket, &landed.session, &landed.machine)
        .map_err(|e| store_failure(&e))?;
    ops.extend(last_holder::update(&ticket, holder.as_ref()));
    apply_in(tx, ops, &landed.session, &landed.machine, now)?;
    Ok(())
}

/// The note on the record of a check that a landing switched on.
pub(super) const SWITCHED_ON: &str = "switched on by the landing that fixed it";

/// The note on the record of a deleted check that a landing explicitly retired.
pub(super) const RETIRED_BY_LANDING: &str = "retired by the landing that deleted it";

/// Explicitly retires each check in `landed.retire`, the landing ticket's own regression checks
/// whose deletion was confirmed by a successful authoritative listing at the candidate. Each
/// regression is marked `retired` (never `fixed`), audited in `check_retirements` and in a
/// ticket comment, and any stale `'off'` switch is cleared so a future deliberate reintroduction
/// still runs. Checks held by another ticket are left alone.
pub(super) fn retire_deleted(
    tx: &mut Transaction,
    landed: &Landed,
    now: Timestamp,
) -> Result<(), Response> {
    if landed.retire.is_empty() {
        return Ok(());
    }
    let fail = |e: ignite_store::StoreError| store_failure(&e);
    let open = tips::open_regressions(tx).map_err(fail)?;
    let commit = landed
        .work
        .commits
        .last()
        .map_or("", ignite_core::ids::Commit::as_str);
    let note = if landed.work.note.trim().is_empty() {
        RETIRED_BY_LANDING
    } else {
        landed.work.note.as_str()
    };
    let mut retired = Vec::new();
    for check in &landed.retire {
        let name = check.as_str();
        let held = open
            .iter()
            .any(|(open_check, ticket)| open_check == name && ticket == landed.ticket.as_str());
        if !held {
            continue;
        }
        tips::regression_retired(tx, name).map_err(fail)?;
        retirements::record(
            tx,
            &Retirement {
                check: name,
                ticket: landed.ticket.as_str(),
                commit,
                actor: landed.session.as_str(),
                machine: landed.machine.as_str(),
                note,
                evidence: "candidate-listing",
                at: now,
            },
        )
        .map_err(fail)?;
        if check_state::state(tx, name).map_err(fail)? == Some(CheckState::Off) {
            let switch = Switch {
                check: name,
                state: CheckState::On,
                actor: landed.session.as_str(),
                machine: landed.machine.as_str(),
                note: RETIRED_BY_LANDING,
                ticket: Some(landed.ticket.as_str()),
                at: now,
            };
            check_state::switch(tx, &switch).map_err(fail)?;
        }
        retired.push(name);
    }
    if !retired.is_empty() {
        let commit_label = if commit.is_empty() {
            "candidate"
        } else {
            commit
        };
        let ops = vec![Operation::Comment {
            id: landed.ticket.as_str().to_owned(),
            text: format!(
                "{} retired deleted regression check(s) at {commit_label}: {}.",
                landed.session,
                retired.join(", ")
            ),
        }];
        apply_in(tx, ops, &landed.session, &landed.machine, now)?;
    }
    Ok(())
}

/// Switches on each check in `landed.switch_on`, the checks of the landing ticket's own
/// regressions that the hub had switched off and that the landing's gate ran and passed. It
/// records the landing's session and machine as who did it, as `ignite flaky on` records its
/// caller. A check that is not off, or whose open regression another ticket holds, is left
/// alone. The worker used to switch such a check on before landing, and every tip round
/// without the fix then failed it again.
pub(super) fn switch_on_fixed(
    tx: &Transaction,
    landed: &Landed,
    now: Timestamp,
) -> Result<(), Response> {
    if landed.switch_on.is_empty() {
        return Ok(());
    }
    let fail = |e: ignite_store::StoreError| store_failure(&e);
    let open = tips::open_regressions(tx).map_err(fail)?;
    for check in &landed.switch_on {
        let check = check.as_str();
        let held = open
            .iter()
            .any(|(name, ticket)| name == check && ticket == landed.ticket.as_str());
        if !held || check_state::state(tx, check).map_err(fail)? != Some(CheckState::Off) {
            continue;
        }
        let switch = Switch {
            check,
            state: CheckState::On,
            actor: landed.session.as_str(),
            machine: landed.machine.as_str(),
            note: SWITCHED_ON,
            ticket: Some(landed.ticket.as_str()),
            at: now,
        };
        check_state::switch(tx, &switch).map_err(fail)?;
    }
    Ok(())
}
