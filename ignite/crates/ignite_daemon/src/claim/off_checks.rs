//! The refusal of `ignite land` and `ignite close` for a regression ticket that still holds a
//! check the hub has switched off.
//!
//! Upkeep switches off a check that holds the main branch back for an hour with no record of
//! catching a real defect. A switched-off check runs in no gate and no tip round, so a landing
//! that left it broken passed its gate, closed the ticket, and the check's next failure, once
//! someone switched it on, reopened that ticket while another worker was already fixing the
//! same check under a follow-up ticket. A landing or close is therefore refused while the
//! ticket holds such a check, until the worker moves it to the ticket that holds the rest of the
//! work. A justiciar can pass `--allow-off-checks`.
//!
//! A landing's gate runs its ticket's own switched-off checks (see `crate::checks::plan`), and
//! the hub switches each one the gate passed back on when the landing is pushed. Workers once
//! had to switch such a check on themselves before landing, and on 2026-11-28 tip rounds at tips
//! that did not have the fix yet failed it again and held the main branch back for up to an
//! hour. So `ignite land` refuses only for a check its gate did not run and pass, such as one
//! that is not in the tree's listing.
//!
//! A check the ticket holds that fails in the gate and also fails at the landing's base was not
//! broken by the change, so it does not refuse the landing either (see `crate::land::base`).
//! The landing pushes, and the hub releases the ticket instead of closing it, with a comment
//! naming the checks still failing. `ignite close` still refuses, so a ticket never closes with
//! a broken check on it. A regression ticket once held 52 checks from eight landings, and its
//! worker's fix for the first could land only after every other check on it passed.

use std::collections::{BTreeMap, BTreeSet};

use ignite_core::ids::{CheckName, TicketId};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::client::{Exit, Reply};

use crate::checks::{CheckRun, GateRun};
use crate::checks::verbs::render;
use crate::server::Context;

/// The flag that lets a landing or close go ahead with switched-off checks on its ticket.
pub const ALLOW: &str = "--allow-off-checks";

/// The flag that explicitly retires a deleted regression check held by the landing's ticket once
/// the gate's authoritative listing confirms the check is gone.
pub const RETIRE: &str = "--retire-check";

/// The checks whose regression `ticket` holds, still unfixed, that the hub has switched off.
/// Empty when the hub cannot be reached: the landing's own hub calls report that.
pub fn on_ticket(ctx: &Context, ticket: &TicketId) -> Vec<CheckName> {
    ticket_regressions(ctx, ticket).0
}

/// The open regressions `ticket` holds: `(switched_off, all_open)`. Empty when the hub cannot be
/// reached: the landing's own hub calls report that.
pub fn ticket_regressions(ctx: &Context, ticket: &TicketId) -> (Vec<CheckName>, Vec<CheckName>) {
    let mut off = Vec::new();
    let mut all = Vec::new();
    for open in ctx.hub.open_regressions().unwrap_or_default() {
        if &open.ticket == ticket {
            if open.off {
                off.push(open.check.clone());
            }
            all.push(open.check);
        }
    }
    (off, all)
}

/// How a landing settles its ticket's regression checks with the hub.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// Switched-off regressions that the landing's gate ran and passed.
    pub switch_on: Vec<CheckName>,
    /// Open regressions explicitly retired after a successful authoritative listing at the
    /// candidate confirmed their deletion.
    pub retire: Vec<CheckName>,
    /// Open regressions held by the ticket that failed in the landing's gate and at its base
    /// too. The hub releases the ticket instead of closing it while any is left.
    pub still_failing: Vec<CheckName>,
}

/// The switched-off checks that a landing's ticket holds, any checks explicitly requested for
/// retirement, and the passes and authoritative listings the landing's gate observed.
#[derive(Debug, Default)]
pub struct Held {
    checks: Vec<CheckName>,
    all_open: BTreeSet<CheckName>,
    requested_retire: Vec<CheckName>,
    passed: BTreeSet<CheckName>,
    failing_at_base: BTreeSet<CheckName>,
    listings: BTreeMap<String, BTreeSet<CheckName>>,
}

impl Held {
    pub fn new(
        checks: Vec<CheckName>,
        all_open: Vec<CheckName>,
        requested_retire: Vec<CheckName>,
    ) -> Self {
        Self {
            checks,
            all_open: all_open.into_iter().collect(),
            requested_retire,
            passed: BTreeSet::new(),
            failing_at_base: BTreeSet::new(),
            listings: BTreeMap::new(),
        }
    }

    /// Notes each held check that `run`, a gate that passed, ran and passed, and updates the
    /// authoritative family listings observed on the candidate. A landing notes every pass,
    /// because a later pass does not run again a family it carries over.
    pub fn note(&mut self, run: &CheckRun) {
        for (check, outcome) in &run.outcomes {
            if matches!(outcome, Outcome::Pass | Outcome::Flaky) && self.checks.contains(check) {
                self.passed.insert(check.clone());
            }
        }
        for (family, listed) in &run.authoritative_listings {
            self.listings.insert(family.clone(), listed.clone());
        }
        for (family, _) in &run.incomplete_families {
            self.listings.remove(family);
        }
        for (family, _) in &run.listing_build_failures {
            self.listings.remove(family);
        }
        for family in &run.unlisted {
            self.listings.remove(family);
        }
        for family in &run.cold_families {
            self.listings.remove(family);
        }
    }

    /// The checks whose open regressions the ticket holds, switched off or not.
    pub fn open(&self) -> &BTreeSet<CheckName> {
        &self.all_open
    }

    /// Notes each held check that `gated`, a gate that passed, left out as known to fail under
    /// `ticket` itself: the landing found it failing at its base as well (see
    /// `crate::land::base`).
    pub fn note_known(&mut self, gated: &GateRun, ticket: &TicketId) {
        for (check, owner) in &gated.known_failing {
            if owner == ticket && self.all_open.contains(check) {
                self.failing_at_base.insert(check.clone());
            }
        }
    }

    /// Exact passes from the gate for the open regressions the landing holds.
    pub fn repair_passes(&self, run: &CheckRun) -> Vec<ignite_core::protocol::hub::ResultKey> {
        run.passed_keys
            .iter()
            .filter(|key| self.all_open.contains(&key.check))
            .cloned()
            .collect()
    }

    pub fn has_regressions(&self) -> bool {
        !self.all_open.is_empty()
    }

    /// Whether the ticket holds any switched-off check or requested any check retirement.
    pub fn any(&self) -> bool {
        !self.checks.is_empty() || !self.requested_retire.is_empty()
    }

    /// Validates any explicit check retirements against authoritative candidate listings and
    /// computes the checks to switch on and retire once the landing is pushed.
    pub fn settle(&self, ticket: &TicketId) -> Result<Settled, Box<Reply>> {
        let mut retire = Vec::new();
        let mut retire_set = BTreeSet::new();
        for check in &self.requested_retire {
            if !self.all_open.contains(check) {
                return Err(Box::new(retire_refusal(
                    format!(
                        "{check} is not an open regression on {ticket}, so this landing cannot \
                         retire it."
                    ),
                    "only an open regression held by this ticket can be retired with --retire-check",
                )));
            }
            let family = check.family();
            match self.listings.get(family) {
                None => {
                    return Err(Box::new(retire_refusal(
                        format!(
                            "cannot retire {check}: this landing has no successful authoritative \
                             listing of {family} (its listing was skipped, cold, failed, or \
                             incomplete)."
                        ),
                        "ensure the landing's gate lists that family authoritatively, or retire \
                         it after a verified tip confirms it absent with `ignite ticket \
                         regression retire`",
                    )));
                }
                Some(listed) if listed.contains(check) => {
                    return Err(Box::new(retire_refusal(
                        format!(
                            "cannot retire {check}: it is still present in {family}'s listing."
                        ),
                        "delete the check before retiring it, or let the gate pass it instead",
                    )));
                }
                Some(_) => {
                    if retire_set.insert(check.clone()) {
                        retire.push(check.clone());
                    }
                }
            }
        }
        let mut switch_on = Vec::new();
        let mut unpassed = Vec::new();
        for check in &self.checks {
            if retire_set.contains(check) || self.failing_at_base.contains(check) {
                continue;
            }
            if self.passed.contains(check) {
                switch_on.push(check.clone());
            } else {
                unpassed.push(check.clone());
            }
        }
        let still_failing = self
            .failing_at_base
            .iter()
            .filter(|check| !retire_set.contains(*check))
            .cloned()
            .collect();
        match refusal("land", ticket, &unpassed) {
            Some(refused) => Err(Box::new(refused)),
            None => Ok(Settled {
                switch_on,
                retire,
                still_failing,
            }),
        }
    }
}

fn retire_refusal(reason: String, next: &str) -> Reply {
    let lines = [
        ("refused".to_owned(), reason),
        ("next".to_owned(), next.to_owned()),
    ];
    Reply::text(Exit::CheckFailed, render(&lines))
}

/// The refusal of `verb` (`land` or `close`) on `ticket` while it holds `checks`, which are
/// switched off and which, for `land`, its gate did not run and pass; `None` when it holds none.
pub fn refusal(verb: &str, ticket: &TicketId, checks: &[CheckName]) -> Option<Reply> {
    if checks.is_empty() {
        return None;
    }
    let names: Vec<&str> = checks.iter().map(CheckName::as_str).collect();
    let (why, fixed, deleted) = if verb == "land" {
        (
            "The gate did not run and pass them, so",
            "the gate runs a switched-off check this ticket holds, and the landing switches it \
             on; a check the gate did not run is not in this tree's listing",
            "for a check this change intentionally deleted, pass `--retire-check <check>`",
        )
    } else {
        (
            "No gate runs them, so",
            "for a check this change fixes, run `ignite flaky on <check> -m \"<what you \
             changed>\"`",
            "for a check intentionally deleted at the verified tip, run `ignite ticket regression \
             retire <check> -m \"<why>\"`",
        )
    };
    let lines = [
        (
            "refused".to_owned(),
            format!(
                "{ticket} holds checks that are switched off and have not passed since they \
                 failed: {}. {why} closing {ticket} now would leave them failing, and their \
                 next failure would reopen it.",
                names.join(", ")
            ),
        ),
        ("fixed".to_owned(), fixed.to_owned()),
        ("deleted".to_owned(), deleted.to_owned()),
        (
            "unfixed".to_owned(),
            "move each check you leave failing to the ticket that holds the rest of its work \
             with `ignite ticket regression move <check> <ticket>`"
                .to_owned(),
        ),
        (
            "next".to_owned(),
            format!("then run ignite {verb} again; a justiciar may pass {ALLOW}"),
        ),
    ];
    Some(Reply::text(Exit::CheckFailed, render(&lines)))
}

/// Takes [`ALLOW`] out of `args`, saying whether it was there.
pub fn take_allow(args: &mut Vec<String>) -> bool {
    let before = args.len();
    args.retain(|arg| arg != ALLOW);
    args.len() != before
}
