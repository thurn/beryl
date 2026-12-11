//! Checks tip verification missed (see "Tip verification" in `docs/ignite.md`).
//!
//! A landing whose gate finds a check failing at the `staging` tip it was rebased onto reports
//! it as a regression ([`FoundBy::Landing`]). That repairs the landing, but tip verification
//! should have found the failure first, and each case points at a gap in it. So when such a
//! report opens or joins a regression ticket, the hub looks at what tip verification did at that
//! tip and at the tips it saw after it, to explain the miss.
//!
//! An exact result or round decision can explain what happened to the check. Family totals
//! only describe the round's coverage. In particular, zero unrun checks do not show that a
//! round listed the failed check or accepted a cached pass for it. If no round finished and no
//! exact pass is recorded, tip verification has not reached the tip yet.
//!
//! A miss adds a comment to the regression ticket, and the dashboard's tips page counts misses
//! per family. When one family is missed [`MISSES_TO_FILE`] times within [`WINDOW_SECONDS`], the
//! hub files one `hub`-labelled ticket for the family, matched by signature, so each later miss
//! adds a comment to it instead of a second ticket.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rusqlite::Connection;

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, InputHash};
use ignite_core::protocol::hub::{FoundBy, RegressionReport};
use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields, TicketType};
use ignite_core::time::Timestamp;
use ignite_core::tipround::{Decision, RoundBudget};
use ignite_store::Result;
use ignite_store::hub::batch::{self, BatchOutcome};
use ignite_store::hub::rows::TipMiss;
use ignite_store::hub::tip_misses::{self, Evidence};

use super::filing::{self, Author, Filing};
use super::signature::Signature;

/// The signature category of a family's missed-checks ticket.
pub const CATEGORY: &str = "tip-miss";

/// How many misses of one family within [`WINDOW_SECONDS`] file its ticket.
pub const MISSES_TO_FILE: usize = 3;

/// The window misses are counted over: seven days.
pub const WINDOW_SECONDS: f64 = 7.0 * 86_400.0;

/// Why tip verification missed a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    StalePass,
    Skipped,
    ReusedPass,
    OutsideRound,
    AfterBudget,
    Unknown,
    Elsewhere,
    Deferred,
}

impl Kind {
    /// The name stored in `tip_misses.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::StalePass => "stale-pass",
            Kind::Skipped => "skipped",
            Kind::ReusedPass => "reused-pass",
            Kind::OutsideRound => "outside-round",
            Kind::AfterBudget => "after-budget",
            Kind::Unknown => "unknown",
            Kind::Elsewhere => "elsewhere",
            Kind::Deferred => "deferred",
        }
    }
}

/// One miss: its kind and the sentence that explains it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Miss {
    pub kind: Kind,
    pub reason: String,
}

fn short(commit: &str) -> &str {
    commit.get(..9).unwrap_or(commit)
}

/// Why tip verification missed `check`, which a landing found failing at `tip`, or `None` when
/// no round has finished at that tip or a later one.
fn explain(
    evidence: &Evidence,
    check: &CheckName,
    tip: &str,
    failed_hash: Option<&InputHash>,
    platform: Option<Os>,
) -> Option<Miss> {
    let family = check.family();
    let at = |commit: &str| {
        if commit == tip {
            format!("at that tip ({})", short(commit))
        } else {
            format!("at a tip first seen later ({})", short(commit))
        }
    };
    if let Some(miss) = failed_hash.and_then(|hash| exact_miss(evidence, hash, at)) {
        return Some(miss);
    }

    let count = |budget: &Option<RoundBudget>, of: fn(&RoundBudget) -> &BTreeMap<String, u32>| {
        budget
            .as_ref()
            .and_then(|budget| of(budget).get(family).copied())
            .filter(|n| *n > 0)
    };
    let left = |budget: &Option<_>| count(budget, |b| &b.unrun);
    let elsewhere = |budget: &Option<_>| count(budget, |b| &b.elsewhere);
    let deferred = |budget: &Option<_>| count(budget, |b| &b.deferred);
    for round in &evidence.rounds {
        if left(&round.budget).is_some() {
            continue;
        }
        if let Some(n) = elsewhere(&round.budget) {
            return Some(Miss {
                kind: Kind::Elsewhere,
                reason: format!(
                    "The tip verification round {} left {n} {family} checks to other machines. Its totals do not say which decision it made for the reported check.",
                    at(&round.commit)
                ),
            });
        }
        // A round that deferred only other platforms' checks says nothing about this one.
        let deferred_here = |budget: &Option<RoundBudget>| {
            budget.as_ref().is_none_or(|budget| {
                platform.is_none_or(|os| {
                    budget
                        .deferred_on
                        .get(family)
                        .is_none_or(|platforms| platforms.contains(&os))
                })
            })
        };
        if deferred_here(&round.budget)
            && let Some(n) = deferred(&round.budget)
        {
            return Some(Miss {
                kind: Kind::Deferred,
                reason: format!(
                    "The tip verification round {} dropped {n} {family} checks for deferred platforms. Its totals do not identify the reported check.",
                    at(&round.commit)
                ),
            });
        }
    }
    if let Some((round, unrun)) = evidence
        .rounds
        .iter()
        .rev()
        .find_map(|round| left(&round.budget).map(|n| (round, n)))
    {
        let why = round
            .budget
            .as_ref()
            .and_then(|budget| budget.ended_by.as_ref())
            .map_or_else(
                || {
                    "The round stopped at a failure or left work for after `master` moved."
                        .to_owned()
                },
                |newer| format!("The newer tip {} ended the round.", short(newer.as_str())),
            );
        return Some(Miss {
            kind: Kind::Skipped,
            reason: format!(
                "The tip verification round {} left {unrun} {family} checks unrun. {why} The total does not identify the reported check.",
                at(&round.commit)
            ),
        });
    }
    let round = evidence.rounds.first()?;
    Some(Miss {
        kind: Kind::Unknown,
        reason: format!(
            "A tip verification round finished {}, but there is no recorded exact decision for the reported check.",
            at(&round.commit)
        ),
    })
}

fn exact_miss(evidence: &Evidence, hash: &InputHash, at: impl Fn(&str) -> String) -> Option<Miss> {
    if let Some(commit) = &evidence.passed_at {
        return Some(Miss {
            kind: Kind::StalePass,
            reason: format!(
                "A tip verification command passed the check {} using the same result key as the landing failure.",
                at(commit)
            ),
        });
    }
    let exact = evidence.rounds.iter().filter_map(|round| {
        let entry = round
            .decision
            .as_ref()
            .filter(|entry| &entry.key.hash == hash)?;
        Some((round, entry.decision))
    });
    // Reusing the failed key is stronger evidence than a different round's plan to
    // run it after promotion or leave it to its runner.
    let priority = |decision| match decision {
        Decision::ReusedPass => 0,
        Decision::OutsideRunnableSet => 2,
        Decision::AfterPromotion => 1,
    };
    if let Some((round, decision)) = exact.min_by_key(|(_, decision)| priority(*decision)) {
        let (kind, action) = match decision {
            Decision::ReusedPass => (Kind::ReusedPass, "accepted a cached pass for the check"),
            Decision::OutsideRunnableSet => (
                Kind::OutsideRound,
                "listed the check outside its runnable set",
            ),
            Decision::AfterPromotion => (Kind::AfterBudget, "scheduled the check after promotion"),
        };
        return Some(Miss {
            kind,
            reason: format!(
                "The round on {} {} {action} with the same result key as the landing failure.",
                round.machine,
                at(&round.commit)
            ),
        });
    }
    None
}

/// When `report` came from a landing, records why tip verification missed its check, adds that
/// to the regression `ticket` as a comment, and files or comments on the family's ticket once
/// the family has been missed [`MISSES_TO_FILE`] times within [`WINDOW_SECONDS`]. Returns the
/// miss recorded, or `None` for a report from tip verification, a tip no round has finished at
/// yet, or a miss already recorded.
pub fn record(
    conn: &mut Connection,
    author: Author,
    report: &RegressionReport,
    failed_hash: Option<&InputHash>,
    ticket: &str,
    now: Timestamp,
) -> Result<Option<Miss>> {
    if report.found_by != FoundBy::Landing {
        return Ok(None);
    }
    let check = report.check.as_str();
    let tip = report
        .detected_at
        .as_ref()
        .unwrap_or(&report.first_bad)
        .as_str();
    let evidence = tip_misses::evidence(conn, check, tip, report.platform, failed_hash)?;
    let Some(mut miss) = explain(&evidence, &report.check, tip, failed_hash, report.platform)
    else {
        return Ok(None);
    };
    if let Some(hash) = failed_hash {
        let platform = report
            .platform
            .map_or("portable", ignite_core::config::Os::as_str);
        let _ = write!(
            miss.reason,
            " The landing's {platform} result key used input hash {hash}."
        );
    }
    let row = TipMiss {
        check_name: check.to_owned(),
        family: report.check.family().to_owned(),
        tip: tip.to_owned(),
        kind: miss.kind.as_str().to_owned(),
        reason: miss.reason.clone(),
        ticket: ticket.to_owned(),
        at: now.to_string(),
    };
    if !tip_misses::record(conn, &row)? {
        return Ok(None);
    }
    let comment = BatchRequest {
        preconditions: Vec::new(),
        ops: vec![Operation::Comment {
            id: ticket.to_owned(),
            text: format!(
                "Tip verification missed {check}: a landing found it failing at the staging \
                 tip it was rebased onto ({}) before tip verification did. {}",
                short(tip),
                miss.reason
            ),
        }],
    };
    if let BatchOutcome::Conflict(conflict) =
        batch::apply(conn, &comment, author.actor, author.machine, now)?
    {
        eprintln!(
            "ignite-hub: the comment on {ticket} about a missed check conflicted at operation {}",
            conflict.failed
        );
    }
    file_family(conn, &row, now)?;
    Ok(Some(miss))
}

/// Files or comments on the family's ticket once its misses within the window reach
/// [`MISSES_TO_FILE`].
/// The hub files it on its own, as upkeep: no one report is the reason for it.
fn file_family(conn: &mut Connection, newest: &TipMiss, now: Timestamp) -> Result<()> {
    // A deferred miss is the fleet's or the family's own setting at work: the platform is
    // verified after `master` moves, and a landing on that platform can reach the failure
    // first. No change to tip verification would run the check sooner, so it files nothing.
    // An unknown miss has no recorded decision for the check: each round keeps only a bounded
    // sample of decisions, so a check that was not already a reported regression usually has
    // none. That says nothing about a gap in tip verification, and a ticket made of such
    // misses would ask a worker to find a cause the hub never recorded.
    let misses: Vec<TipMiss> = tip_misses::since(
        conn,
        Some(&newest.family),
        now.plus_seconds(-WINDOW_SECONDS),
    )?
    .into_iter()
    .filter(|miss| miss.kind != Kind::Deferred.as_str() && miss.kind != Kind::Unknown.as_str())
    .collect();
    if misses.len() < MISSES_TO_FILE {
        return Ok(());
    }
    let family = &newest.family;
    let mut body = format!(
        "Tip verification missed {count} {family} checks in the last seven days: each time, a \
         landing found the check failing at the staging tip it was rebased onto before tip \
         verification reported it. Find what keeps tip verification from running these checks \
         at the tips where they fail, and fix it (see \"Tip verification\" in docs/ignite.md).\n",
        count = misses.len()
    );
    for miss in &misses {
        let _ = write!(
            body,
            "\n- {} at {} ({}, regression {}): {}",
            miss.check_name,
            short(&miss.tip),
            miss.kind,
            miss.ticket,
            miss.reason
        );
    }
    let filing = Filing {
        signature: Signature::of_subject(family, CATEGORY),
        evidence: format!("{}@{}", newest.check_name, newest.tip),
        fields: TicketFields {
            title: Some(format!("Tip verification misses failing {family} checks")),
            body: Some(body),
            ticket_type: Some(TicketType::Task),
            priority: Some(2),
            labels: Some(vec![
                "improvement".to_owned(),
                format!("rule:{CATEGORY}"),
                format!("check:{family}"),
            ]),
            ..TicketFields::default()
        },
        deps: Vec::new(),
        released: false,
        person: false,
    };
    filing::file(conn, filing::UPKEEP, &filing, now)?;
    Ok(())
}
