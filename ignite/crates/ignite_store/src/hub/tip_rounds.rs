//! Tip verification rounds: the costs a round cuts its claims by, frozen per tip and family, and
//! the record of where each finished round's time went (see "How long a round takes" in
//! `docs/ignite.md`).

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use ignite_core::score::BILLIONS_PER_CPU_SECOND;
use ignite_core::time::Timestamp;
use ignite_core::tipround::{
    FamilySpan, ROUND_DECISION_LIMIT, SpanPhase, TipActivity, TipCosts, TipCostsCursor,
    TipCostsPage, TipCostsRequest, TipRound, TipRoundsWithoutVerdict, merge_spans,
};

use crate::hub::results::parse;
use crate::hub::{checks, meta};
use crate::{Result, StoreError};

/// How long frozen costs are kept. A round verifies the newest tip, so costs for a tip older
/// than this are never asked for again.
pub const COSTS_KEPT_SECONDS: f64 = 86_400.0;

/// How long each round's spans are kept: the longest window the dashboard shows.
pub const SPANS_KEPT_SECONDS: f64 = 30.0 * 86_400.0;

/// Each machine reports its current round alongside its heartbeat. An empty report clears the
/// previous round even if the machine remains online.
pub(super) fn record_activity(
    conn: &Connection,
    machine: &str,
    activity: Option<&TipActivity>,
) -> Result<()> {
    let key = format!("tip_activity.{machine}");
    if let Some(activity) = activity {
        meta::put(conn, &key, activity)?;
    } else {
        conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    }
    Ok(())
}

pub fn activity(conn: &Connection, machine: &str) -> Result<Option<TipActivity>> {
    meta::get(conn, &format!("tip_activity.{machine}"))
}

/// The `meta` key prefix of each machine's rounds without a verdict, followed by its ID.
const WITHOUT_VERDICT_KEY: &str = "tip_rounds_without_verdict.";

/// Stores the rounds without a verdict a machine reported with its heartbeat, as
/// [`record_activity`] stores its current round. An empty report clears them.
pub(super) fn record_without_verdict(
    conn: &Connection,
    machine: &str,
    rounds: Option<&TipRoundsWithoutVerdict>,
) -> Result<()> {
    let key = format!("{WITHOUT_VERDICT_KEY}{machine}");
    if let Some(rounds) = rounds {
        meta::put(conn, &key, rounds)?;
    } else {
        conn.execute("DELETE FROM meta WHERE key = ?1", [key])?;
    }
    Ok(())
}

/// Each registered machine's rounds without a verdict, by its name, sorted by name.
pub fn without_verdict(conn: &Connection) -> Result<Vec<(String, TipRoundsWithoutVerdict)>> {
    let mut select = conn.prepare_cached(
        "SELECT m.name, meta.value FROM meta JOIN machines m ON meta.key = ?1 || m.id
         ORDER BY m.name, m.id",
    )?;
    let rows = select
        .query_map([WITHOUT_VERDICT_KEY], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(name, json)| {
            let rounds = serde_json::from_str(&json).map_err(|error| {
                StoreError::Invalid(format!("rounds without a verdict on {name}: {error}"))
            })?;
            Ok((name, rounds))
        })
        .collect()
}

/// The costs and claim length a round at `request.commit` cuts `request.family` by. The first
/// request for a tip and family freezes them, with the claim length it names less the family's
/// start-up, which each claim's command pays once on top of its checks' costs (at least half the
/// length named); every later request gets the same answer, whatever costs were recorded since.
/// Frozen costs older than [`COSTS_KEPT_SECONDS`] are deleted.
pub fn costs(conn: &Connection, request: &TipCostsRequest, now: Timestamp) -> Result<TipCosts> {
    Ok(snapshot(conn, request, now, None)?.1)
}

/// Pages the same saved costs as the legacy route. A continuation can only read the snapshot
/// that issued its cursor, even if an old snapshot expires between requests.
pub fn costs_page(
    conn: &Connection,
    request: &TipCostsRequest,
    now: Timestamp,
    after: Option<&TipCostsCursor>,
    limit: usize,
) -> Result<TipCostsPage> {
    use std::ops::Bound::{Excluded, Unbounded};

    let (frozen_at, costs) = snapshot(conn, request, now, after)?;
    let start = after.map_or(Unbounded, |cursor| Excluded(cursor.check.as_str()));
    let mut rows = costs.costs.range::<str, _>((start, Unbounded));
    let page: BTreeMap<_, _> = rows
        .by_ref()
        .take(limit)
        .map(|(name, cost)| (name.clone(), *cost))
        .collect();
    let next_after = page
        .last_key_value()
        .filter(|_| rows.next().is_some())
        .map(|(name, _)| {
            Ok::<_, StoreError>(TipCostsCursor {
                check: parse("check name", name)?,
                frozen_at,
            })
        })
        .transpose()?;
    Ok(TipCostsPage {
        costs: TipCosts {
            claim_seconds: costs.claim_seconds,
            costs: page,
        },
        next_after,
    })
}

fn snapshot(
    conn: &Connection,
    request: &TipCostsRequest,
    now: Timestamp,
    after: Option<&TipCostsCursor>,
) -> Result<(Timestamp, TipCosts)> {
    let current = frozen(conn, request)?;
    if let Some(cursor) = after {
        return current
            .filter(|(at, _)| *at == cursor.frozen_at)
            .ok_or_else(|| StoreError::Rejected("the frozen cost snapshot expired".to_owned()));
    }
    if let Some(saved) = current {
        return Ok(saved);
    }
    let fresh = TipCosts {
        claim_seconds: claim_seconds(conn, request)?,
        costs: recorded(conn, &request.family)?,
    };
    let json =
        serde_json::to_string(&fresh.costs).map_err(|e| StoreError::Invalid(e.to_string()))?;
    conn.execute(
        "DELETE FROM tip_costs WHERE at < ?1",
        params![now.plus_seconds(-COSTS_KEPT_SECONDS).to_string()],
    )?;
    // Two machines may ask at once: the first insert wins, and both read it back.
    conn.execute(
        "INSERT OR IGNORE INTO tip_costs (commit_sha, family, claim_seconds, costs, at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            request.commit.as_str(),
            request.family,
            fresh.claim_seconds,
            json,
            now.to_string()
        ],
    )?;
    Ok(frozen(conn, request)?.unwrap_or((now, fresh)))
}

fn frozen(conn: &Connection, request: &TipCostsRequest) -> Result<Option<(Timestamp, TipCosts)>> {
    let row: Option<(String, f64, String)> = conn
        .query_row(
            "SELECT at, claim_seconds, costs FROM tip_costs WHERE commit_sha = ?1 AND family = ?2",
            params![request.commit.as_str(), request.family],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    row.map(|(at, claim_seconds, json)| {
        let costs = serde_json::from_str(&json).map_err(|error| {
            StoreError::Invalid(format!("frozen costs of {}: {error}", request.family))
        })?;
        Ok((
            parse("frozen cost time", &at)?,
            TipCosts {
                claim_seconds,
                costs,
            },
        ))
    })
    .transpose()
}

/// The claim length named in `request` less the family's start-up in CPU seconds (from its
/// instruction counts where known), and never less than half the length named.
fn claim_seconds(conn: &Connection, request: &TipCostsRequest) -> Result<f64> {
    let startup = checks::startup(conn, &request.family)?;
    let seconds = startup
        .billions
        .map(|billions| billions / BILLIONS_PER_CPU_SECOND)
        .or(startup.cpu_s)
        .unwrap_or(0.0);
    Ok((request.claim_seconds - seconds).max(request.claim_seconds / 2.0))
}

/// Each recorded check of `family` with the median of its kept costs, in CPU seconds. Costs
/// kept in billions of instructions convert at [`BILLIONS_PER_CPU_SECOND`]. A kept cost leaves
/// out the family's start-up (see [`checks::without_startup`]), so it no longer shrinks as the
/// batch grows, and the median is the steadiest measure of what the check adds. Before the
/// start-up was taken out, the lowest cost was used, as the one from the largest batch.
fn recorded(conn: &Connection, family: &str) -> Result<BTreeMap<String, f64>> {
    let mut select = conn.prepare(
        "SELECT check_name, costs, unit FROM check_costs
         WHERE substr(check_name, 1, length(?1) + 1) = ?1 || ':'",
    )?;
    let rows = select
        .query_map(params![family], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut costs = BTreeMap::new();
    for (check, json, unit) in rows {
        let kept: Vec<f64> = serde_json::from_str(&json)
            .map_err(|error| StoreError::Invalid(format!("stored costs of {check}: {error}")))?;
        let kept: Vec<f64> = kept
            .into_iter()
            .filter(|cost| cost.is_finite() && *cost >= 0.0)
            .collect();
        if let Some(median) = checks::median(&kept) {
            let seconds = if unit == "cpu_s" {
                median
            } else {
                median / BILLIONS_PER_CPU_SECOND
            };
            costs.insert(check, seconds);
        }
    }
    Ok(costs)
}

/// Stores one finished round with its spans, and deletes the spans of rounds more than
/// [`SPANS_KEPT_SECONDS`] older than it.
pub fn record(conn: &Connection, round: &TipRound) -> Result<()> {
    let budget = round
        .budget
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    let decisions = (!round.decisions.is_empty())
        .then(|| {
            serde_json::to_string(
                &round.decisions[..round.decisions.len().min(ROUND_DECISION_LIMIT)],
            )
        })
        .transpose()
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    // One transaction, so a round is never stored with only some of its spans.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT INTO tip_rounds (commit_sha, machine, at, wall_s, ran, cached, checks_s,
                                 listing_s, building_s, waiting_s, budget, listing_alone_s, sleep_s,
                                 decisions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            round.commit.as_str(),
            round.machine.as_str(),
            round.at.to_string(),
            round.wall_s,
            round.ran,
            round.cached,
            round.checks_s,
            round.listing_s,
            round.building_s,
            round.waiting_s,
            budget,
            round.listing_alone_s,
            round.sleep_s,
            decisions,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let mut insert = tx.prepare_cached(
        "INSERT INTO tip_round_spans (round, family, phase, start_s, end_s)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    // Merged again so that the cap on spans holds whatever a daemon sends.
    for span in &merge_spans(round.spans.clone()) {
        insert.execute(params![
            id,
            span.family,
            span.phase.as_str(),
            span.start_s,
            span.end_s
        ])?;
    }
    // Round IDs grow with time, so the first round kept bounds the spans by the index on `round`.
    drop(insert);
    tx.execute(
        "DELETE FROM tip_round_spans
         WHERE round < (SELECT min(id) FROM tip_rounds WHERE at >= ?1)",
        params![round.at.plus_seconds(-SPANS_KEPT_SECONDS).to_string()],
    )?;
    tx.commit()?;
    Ok(())
}

/// The spans of round `round_id`, in the order [`ignite_core::tipround::merge_spans`] gave
/// them: by family, then start.
pub fn spans(conn: &Connection, round_id: i64) -> Result<Vec<FamilySpan>> {
    let mut select = conn.prepare_cached(
        "SELECT family, phase, start_s, end_s FROM tip_round_spans WHERE round = ?1
         ORDER BY rowid",
    )?;
    let rows = select
        .query_map([round_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, f64>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(family, phase, start_s, end_s)| {
            Ok(FamilySpan {
                phase: SpanPhase::parse(&phase).ok_or_else(|| {
                    StoreError::Invalid(format!("a span of round {round_id}: phase {phase}"))
                })?,
                family,
                start_s,
                end_s,
            })
        })
        .collect()
}

/// The newest round that has spans, with its ID, if any.
pub fn newest_with_spans(conn: &Connection) -> Result<Option<(i64, TipRound)>> {
    let id: Option<i64> = conn.query_row("SELECT max(round) FROM tip_round_spans", [], |row| {
        row.get(0)
    })?;
    let Some(id) = id else {
        return Ok(None);
    };
    Ok(rounds(conn, "WHERE id = ?1", id)?.into_iter().next())
}

/// Round `id` with its ID, if it exists and recorded spans.
pub fn with_spans(conn: &Connection, id: i64) -> Result<Option<(i64, TipRound)>> {
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tip_round_spans WHERE round = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if !has {
        return Ok(None);
    }
    Ok(rounds(conn, "WHERE id = ?1", id)?.into_iter().next())
}

/// The IDs of the nearest rounds with spans before and after round `id`, in that order.
pub fn neighbours_with_spans(conn: &Connection, id: i64) -> Result<(Option<i64>, Option<i64>)> {
    let previous = conn.query_row(
        "SELECT max(round) FROM tip_round_spans WHERE round < ?1",
        [id],
        |row| row.get(0),
    )?;
    let next = conn.query_row(
        "SELECT min(round) FROM tip_round_spans WHERE round > ?1",
        [id],
        |row| row.get(0),
    )?;
    Ok((previous, next))
}

/// The newest `limit` rounds, newest first, each with its spans.
pub fn recent(conn: &Connection, limit: u32) -> Result<Vec<TipRound>> {
    Ok(rounds(conn, "ORDER BY at DESC, id DESC LIMIT ?1", limit)?
        .into_iter()
        .map(|(_, round)| round)
        .collect())
}

/// The rounds that `clause`, with `?1` bound to `value`, picks from `tip_rounds`, in its order,
/// each with its ID and spans.
fn rounds(
    conn: &Connection,
    clause: &str,
    value: impl rusqlite::ToSql,
) -> Result<Vec<(i64, TipRound)>> {
    let mut select = conn.prepare_cached(&format!(
        "SELECT commit_sha, machine, at, wall_s, ran, cached, checks_s, listing_s, building_s,
                waiting_s, budget, listing_alone_s, sleep_s, decisions, id
         FROM tip_rounds {clause}"
    ))?;
    let rows = select
        .query_map(params![value], |row| {
            Ok((
                row.get::<_, i64>(14)?,
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                [
                    row.get::<_, f64>(3)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                ],
                (row.get::<_, u32>(4)?, row.get::<_, u32>(5)?),
                row.get::<_, Option<String>>(10)?,
                (
                    row.get::<_, Option<f64>>(11)?,
                    row.get::<_, Option<f64>>(12)?,
                ),
                row.get::<_, Option<String>>(13)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(
            |(
                id,
                commit,
                machine,
                at,
                seconds,
                (ran, cached),
                budget,
                (listing_alone_s, sleep_s),
                decisions,
            )| {
                let [wall_s, checks_s, listing_s, building_s, waiting_s] = seconds;
                let budget = budget
                    .map(|json| serde_json::from_str(&json))
                    .transpose()
                    .map_err(|e| StoreError::Invalid(format!("a round's budget: {e}")))?;
                let round = TipRound {
                    commit: parse("commit", &commit)?,
                    machine: parse("machine", &machine)?,
                    at: parse("time", &at)?,
                    wall_s,
                    sleep_s,
                    ran,
                    cached,
                    checks_s,
                    listing_s,
                    listing_alone_s,
                    building_s,
                    waiting_s,
                    budget,
                    decisions: decisions
                        .map(|json| serde_json::from_str(&json))
                        .transpose()
                        .map_err(|e| {
                            StoreError::Invalid(format!("a round's check decisions: {e}"))
                        })?
                        .unwrap_or_default(),
                    spans: spans(conn, id)?,
                };
                Ok((id, round))
            },
        )
        .collect()
}

/// The newest round, if any was recorded.
pub fn last(conn: &Connection) -> Result<Option<TipRound>> {
    Ok(recent(conn, 1)?.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::{self, checks};
    use ignite_core::ids::{Commit, MachineId};

    fn request(commit: &str, claim_seconds: f64) -> TipCostsRequest {
        TipCostsRequest {
            commit: Commit::new(commit).unwrap(),
            family: "unit".to_owned(),
            claim_seconds,
        }
    }

    #[test]
    fn a_claim_leaves_room_for_its_commands_start_up() {
        let conn = hub::open_in_memory().unwrap();
        // Commands of `unit` that each cost 17 billion (one CPU second) to start, and 1.7
        // billion a check.
        for (id, size) in [(1_i64, 10_i64), (2, 20), (3, 10), (4, 20), (5, 30)] {
            let billions = 17.0 + 1.7 * size as f64;
            conn.execute(
                "INSERT INTO records (id, machine, verb, class, family, queued_s, wall_s, cpu_s,
                                      instructions, peak_mb, ignite, at)
                 VALUES (?1, 'm-1', 'tip', 'tip', 'unit', 0, 1, 1, ?2, 0, 'x', 'x')",
                params![id, billions * 1e9],
            )
            .unwrap();
            for n in 0..size {
                conn.execute(
                    "INSERT INTO results (check_name, hash, platform, outcome, machine, record,
                                          at, last_lookup)
                     VALUES (?1, ?2, '', 'pass', 'm-1', ?3, 'x', 'x')",
                    params![format!("unit:c{n}"), id.to_string(), id],
                )
                .unwrap();
            }
        }
        let at = Timestamp::EPOCH;
        let costs = costs(&conn, &request("abcd", 60.0), at).unwrap();
        assert!((costs.claim_seconds - 59.0).abs() < 1e-9, "{costs:?}");
        // A start-up longer than half the claim leaves half of it.
        let short = super::costs(&conn, &request("ef01", 1.5), at).unwrap();
        assert!((short.claim_seconds - 0.75).abs() < 1e-9, "{short:?}");
    }

    #[test]
    fn costs_are_frozen_for_a_tip_at_the_first_request() {
        let conn = hub::open_in_memory().unwrap();
        checks::add_cost(&conn, "unit:a", 2.0, "cpu_s", 0).unwrap();
        checks::add_cost(&conn, "unit:a", 1.0, "cpu_s", 0).unwrap();
        checks::add_cost(&conn, "unit:b", 34.0, "instructions", 0).unwrap();
        checks::add_cost(&conn, "unitx:c", 5.0, "cpu_s", 0).unwrap();
        let now = Timestamp::EPOCH;

        let first = costs(&conn, &request("abcd", 60.0), now).unwrap();
        // The median kept cost, instructions converted, and no check of another family.
        assert_eq!(
            first.costs,
            BTreeMap::from([("unit:a".to_owned(), 1.5), ("unit:b".to_owned(), 2.0)])
        );

        // Costs recorded since, and another machine's claim length, change nothing for the tip.
        checks::add_cost(&conn, "unit:a", 0.5, "cpu_s", 0).unwrap();
        let second = costs(&conn, &request("abcd", 30.0), now.plus_seconds(10.0)).unwrap();
        assert_eq!(second, first);
        // A new tip sees them.
        let newer = costs(&conn, &request("ef01", 30.0), now.plus_seconds(10.0)).unwrap();
        assert!((newer.costs["unit:a"] - 1.0).abs() < f64::EPSILON);
        assert!((newer.claim_seconds - 30.0).abs() < f64::EPSILON);

        // Within the day the old tips' costs are kept; a day on, they are gone.
        let left = || -> u32 {
            conn.query_row("SELECT count(*) FROM tip_costs", [], |row| row.get(0))
                .unwrap()
        };
        costs(&conn, &request("2345", 60.0), now.plus_seconds(86_000.0)).unwrap();
        assert_eq!(left(), 3);
        costs(&conn, &request("6789", 60.0), now.plus_seconds(86_420.0)).unwrap();
        assert_eq!(left(), 2, "only the tips of the last day are left");
    }

    #[test]
    fn the_last_round_is_the_newest() {
        let conn = hub::open_in_memory().unwrap();
        assert_eq!(last(&conn).unwrap(), None);
        let round = |commit: &str, at: f64| TipRound {
            commit: Commit::new(commit).unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            at: Timestamp::EPOCH.plus_seconds(at),
            wall_s: 600.0,
            ran: 3,
            cached: 4,
            checks_s: 400.0,
            listing_s: 180.0,
            listing_alone_s: None,
            sleep_s: None,
            building_s: 10.0,
            waiting_s: 5.0,
            budget: None,
            decisions: Vec::new(),
            spans: Vec::new(),
        };
        record(&conn, &round("abcd", 10.0)).unwrap();
        let mut newest = round("ef01", 20.0);
        newest.sleep_s = Some(150.0);
        newest.budget = Some(ignite_core::tipround::RoundBudget {
            seconds: 300.0,
            rate: 39.5,
            within: 4,
            within_billions: 900.0,
            after: 12,
            after_billions: 30_000.0,
            master_s: Some(200.0),
            // What a round left unrun is kept for the hub to explain a missed check.
            unrun: std::collections::BTreeMap::from([("unit".to_owned(), 3)]),
            ended_by: Some(Commit::new("ff00").unwrap()),
            ..Default::default()
        });
        record(&conn, &newest).unwrap();
        assert_eq!(last(&conn).unwrap(), Some(newest));
        assert_eq!(recent(&conn, 5).unwrap().len(), 2);
    }

    /// A round's spans come back as recorded, the newest round with spans is found past a
    /// newer one without, and a round recorded 30 days on deletes the old round's spans.
    #[test]
    fn a_rounds_spans_round_trip_and_are_pruned_after_thirty_days() {
        use ignite_core::tipround::{FamilySpan, SpanPhase};
        let conn = hub::open_in_memory().unwrap();
        assert_eq!(newest_with_spans(&conn).unwrap(), None);
        let span = |family: &str, phase, start_s, end_s| FamilySpan {
            family: family.to_owned(),
            phase,
            start_s,
            end_s,
        };
        let round = |commit: &str, at: f64, spans: Vec<FamilySpan>| TipRound {
            commit: Commit::new(commit).unwrap(),
            machine: MachineId::new("m-1").unwrap(),
            at: Timestamp::EPOCH.plus_seconds(at),
            wall_s: 600.0,
            ran: 3,
            cached: 4,
            checks_s: 400.0,
            listing_s: 180.0,
            listing_alone_s: None,
            sleep_s: None,
            building_s: 10.0,
            waiting_s: 5.0,
            budget: None,
            decisions: Vec::new(),
            spans,
        };
        let spanned = round(
            "abcd",
            10.0,
            vec![
                span("lint", SpanPhase::Listing, 0.0, 4.5),
                span("unit", SpanPhase::Building, 0.0, 20.0),
                span("unit", SpanPhase::Waiting, 20.0, 25.0),
                span("unit", SpanPhase::ChecksBefore, 25.0, 55.0),
                span("unit", SpanPhase::ChecksAfter, 55.0, 65.0),
            ],
        );
        record(&conn, &spanned).unwrap();
        record(&conn, &round("ef01", 20.0, Vec::new())).unwrap();

        let (id, newest) = newest_with_spans(&conn).unwrap().unwrap();
        assert_eq!(newest, spanned);
        assert_eq!(spans(&conn, id).unwrap(), spanned.spans);
        assert_eq!(recent(&conn, 5).unwrap()[1], spanned);

        record(
            &conn,
            &round("2345", 10.0 + SPANS_KEPT_SECONDS - 1.0, Vec::new()),
        )
        .unwrap();
        assert_eq!(spans(&conn, id).unwrap().len(), 5, "kept within 30 days");
        record(&conn, &round("6789", 20.0 + SPANS_KEPT_SECONDS, Vec::new())).unwrap();
        assert_eq!(spans(&conn, id).unwrap(), Vec::new());
        assert_eq!(newest_with_spans(&conn).unwrap(), None);
    }
}
