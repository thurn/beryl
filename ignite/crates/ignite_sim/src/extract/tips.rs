//! The tip verification and repair tables: `tips`, `tip_rounds`, `tip_round_spans`,
//! `tip_costs`, `regressions`, `fix_outcomes`, `reverts`, `emergencies`, `flakes` and
//! `explore`, from the hub tables of those names (`check_fix_outcomes`, `landing_recoveries`,
//! `emergency_history` and `flaky` for the renamed ones).
//!
//! - A tip whose verification finished after the window's end reads as still `verifying`.
//! - The hub keeps one `regressions` row per check, the latest: a check that regressed twice
//!   shows only its second regression. A regression is in the snapshot when its ticket was open
//!   at some time in the window. A ticket closed after the window's end reads as open.
//! - `tip_costs` keeps only recent rows: on 2026-12-11 its oldest was from 2026-12-10 12:58 PT.
//! - A revert's check is the first check its ticket's history names for the revert. The hub
//!   records no reason for a revert, so `reason` holds what became of the reverted ticket by
//!   the extraction (`landed`, `closed`, `superseded`, or `open` while it is neither).

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};

use crate::snapshot::{
    Emergency, Explore, FixOutcome, Flake, Regression, Revert, Snapshot, SnapshotError, Tip,
    TipCost, TipRound, TipRoundSpan,
};

use super::tickets::All;
use super::{Source, before, time};

pub(super) fn fill(
    src: &Source<'_>,
    all: &All,
    snapshot: &mut Snapshot,
) -> Result<(), SnapshotError> {
    snapshot.tips = tips(src)?;
    snapshot.tip_rounds = rounds(src)?;
    snapshot.tip_round_spans = spans(src, &snapshot.tip_rounds)?;
    snapshot.tip_costs = costs(src)?;
    snapshot.regressions = regressions(src, all)?;
    snapshot.fix_outcomes = fix_outcomes(src)?;
    snapshot.reverts = reverts(src)?;
    snapshot.emergencies = emergencies(src)?;
    snapshot.flakes = flakes(src)?;
    snapshot.explore = explore(src)?;
    Ok(())
}

fn tips(src: &Source<'_>) -> Result<Vec<Tip>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT commit_sha, seen, verified, state FROM tips
         WHERE seen >= ?1 AND seen < ?2 ORDER BY seen, commit_sha",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(commit_sha, seen, verified, state)| {
            let verified = before(verified.as_deref(), src.args.to)?;
            let state = if verified.is_none() && (state == "verified" || state == "failed") {
                "verifying".to_owned()
            } else {
                state
            };
            Ok(Tip {
                commit_sha,
                seen: time(&seen)?,
                verified,
                state,
            })
        })
        .collect()
}

fn rounds(src: &Source<'_>) -> Result<Vec<TipRound>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT id, commit_sha, machine, at, wall_s, ran, cached, checks_s, listing_s, building_s,
                waiting_s
         FROM tip_rounds WHERE at >= ?1 AND at < ?2 ORDER BY id",
        params![warm, to],
        |r| {
            Ok((
                TipRound {
                    id: r.get(0)?,
                    commit_sha: r.get(1)?,
                    machine: r.get(2)?,
                    at: ignite_core::time::Timestamp::EPOCH,
                    wall_s: r.get(4)?,
                    ran: r.get(5)?,
                    cached: r.get(6)?,
                    checks_s: r.get(7)?,
                    listing_s: r.get(8)?,
                    building_s: r.get(9)?,
                    waiting_s: r.get(10)?,
                },
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(mut round, at)| {
            round.at = time(&at)?;
            round.machine = src.name(&round.machine);
            Ok(round)
        })
        .collect()
}

fn spans(src: &Source<'_>, rounds: &[TipRound]) -> Result<Vec<TipRoundSpan>, SnapshotError> {
    let (Some(low), Some(high)) = (rounds.first(), rounds.last()) else {
        return Ok(Vec::new());
    };
    src.all(
        "SELECT round, family, phase, start_s, end_s FROM tip_round_spans
         WHERE round BETWEEN ?1 AND ?2 ORDER BY round, rowid",
        params![low.id, high.id],
        |r| {
            Ok(TipRoundSpan {
                round: r.get(0)?,
                family: r.get(1)?,
                phase: r.get(2)?,
                start_s: r.get(3)?,
                end_s: r.get(4)?,
            })
        },
    )
}

fn costs(src: &Source<'_>) -> Result<Vec<TipCost>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT commit_sha, family, claim_seconds, costs, at FROM tip_costs
         WHERE at >= ?1 AND at < ?2 ORDER BY at, commit_sha, family",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(commit_sha, family, claim_seconds, costs, at)| {
            let costs: BTreeMap<String, f64> = serde_json::from_str(&costs)
                .map_err(|e| SnapshotError(format!("tip_costs.costs: {e}")))?;
            Ok(TipCost {
                commit_sha,
                family,
                claim_seconds,
                costs,
                at: time(&at)?,
            })
        })
        .collect()
}

fn regressions(src: &Source<'_>, all: &All) -> Result<Vec<Regression>, SnapshotError> {
    let (warm, to) = (src.args.warmup_from, src.args.to);
    let rows = src.all(
        "SELECT check_name, ticket, first_bad, last_good, state, platform, culprit_ticket
         FROM regressions ORDER BY check_name",
        [],
        |r| {
            Ok(Regression {
                check_name: r.get(0)?,
                ticket: r.get(1)?,
                first_bad: r.get(2)?,
                last_good: r.get(3)?,
                state: r.get(4)?,
                platform: r.get(5)?,
                culprit_ticket: r.get(6)?,
                created: None,
                closed: None,
            })
        },
    )?;
    Ok(rows
        .into_iter()
        .filter_map(|mut row| {
            let ticket = all.get(&row.ticket)?;
            if ticket.created >= to || ticket.closed.is_some_and(|c| c < warm) {
                return None;
            }
            row.created = Some(ticket.created);
            row.closed = ticket.closed.filter(|&c| c < to);
            if row.closed.is_none() {
                "open".clone_into(&mut row.state);
            }
            Some(row)
        })
        .collect())
}

fn fix_outcomes(src: &Source<'_>) -> Result<Vec<FixOutcome>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT check_name, ticket, at, outcome, source, first_bad, fixing_commit
         FROM check_fix_outcomes WHERE at >= ?1 AND at < ?2 ORDER BY at, close_seq, check_name",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(2)?,
                FixOutcome {
                    check_name: r.get(0)?,
                    ticket: r.get(1)?,
                    at: ignite_core::time::Timestamp::EPOCH,
                    outcome: r.get(3)?,
                    source: r.get(4)?,
                    first_bad: r.get(5)?,
                    fixing_commit: r.get(6)?,
                },
            ))
        },
    )?;
    rows.into_iter()
        .map(|(at, mut row)| {
            row.at = time(&at)?;
            Ok(row)
        })
        .collect()
}

fn reverts(src: &Source<'_>) -> Result<Vec<Revert>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT ticket, revert, reverted_at, outcome FROM landing_recoveries
         WHERE reverted_at >= ?1 AND reverted_at < ?2 ORDER BY reverted_at, ticket",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        },
    )?;
    let mut check = src.conn.prepare(
        "SELECT json_extract(change, '$.metadata[1].reverted.checks[0]') FROM history
         WHERE ticket = ?1 AND json_extract(change, '$.metadata[1].reverted.revert') = ?2
         ORDER BY seq LIMIT 1",
    )?;
    let mut out = Vec::new();
    for (culprit, revert, at, outcome) in rows {
        let check_name = check
            .query_row([&culprit, &revert], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
        out.push(Revert {
            culprit,
            revert,
            check_name,
            reason: outcome.unwrap_or_else(|| "open".to_owned()),
            at: time(&at)?,
        });
    }
    Ok(out)
}

fn emergencies(src: &Source<'_>) -> Result<Vec<Emergency>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT seq, at, kind, ticket, session FROM emergency_history
         WHERE at >= ?1 AND at < ?2 ORDER BY seq",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(1)?,
                Emergency {
                    seq: r.get(0)?,
                    at: ignite_core::time::Timestamp::EPOCH,
                    kind: r.get(2)?,
                    ticket: r.get(3)?,
                    session: r.get(4)?,
                },
            ))
        },
    )?;
    rows.into_iter()
        .map(|(at, mut row)| {
            row.at = time(&at)?;
            Ok(row)
        })
        .collect()
}

fn flakes(src: &Source<'_>) -> Result<Vec<Flake>, SnapshotError> {
    let (warm, to) = src.bounds();
    let rows = src.all(
        "SELECT check_name, commit_sha, machine, at FROM flaky
         WHERE at >= ?1 AND at < ?2 ORDER BY at, check_name",
        params![warm, to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        },
    )?;
    rows.into_iter()
        .map(|(check_name, commit_sha, machine, at)| {
            Ok(Flake {
                check_name,
                commit_sha,
                machine: src.name(&machine),
                at: time(&at)?,
            })
        })
        .collect()
}

fn explore(src: &Source<'_>) -> Result<Vec<Explore>, SnapshotError> {
    let (first, last) = (src.args.warmup_from.day(), src.args.to.day());
    src.all(
        "SELECT family, day, bugs, instructions FROM explore
         WHERE day >= ?1 AND day <= ?2 ORDER BY day, family",
        params![first, last],
        |r| {
            Ok(Explore {
                family: r.get(0)?,
                day: r.get(1)?,
                bugs: r.get(2)?,
                instructions: r.get(3)?,
            })
        },
    )
}
