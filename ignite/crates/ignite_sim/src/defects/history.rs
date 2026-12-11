//! Building the defects of the snapshot's history, and the flake rates of its checks.
//!
//! Assumptions, each with its evidence or the reason none exists:
//!
//! - **A gate is a command of class `land`** (the landing gate's class) or of verb `land`.
//!   `ignite check` gates a worker runs count when the daemon ran them in that class.
//! - **Gate-caught defects.** One per (ticket, family) of a gate whose non-flaky failures include
//!   that family, when the ticket's next gate has no non-flaky failure in the family. A gate
//!   with no later gate yields nothing: the snapshot cannot say whether the ticket fixed it. The
//!   next gate is assumed to have run the family, because the snapshot keeps failures, not the
//!   list of checks each gate ran. A failure whose rerun passed (`failures.flaky`) is a flake,
//!   never a defect. A ticket missing from `tickets` yields no defect, since it has no landing
//!   to bring one.
//! - **Tip-caught defects.** The snapshot has no `tips.observed_failures`, so "every check that
//!   failed on the same tips with the same culprit" is read as: every `regressions` row with the
//!   same culprit ticket and first bad commit (the hub files checks with the same first bad
//!   commit on one ticket), plus every non-flaky failure of a `tip`-class command run at that
//!   first bad commit. Rows are grouped by (culprit, first bad commit) into one defect. A
//!   culprit ticket missing from `tickets` makes the defect an outside one.
//! - **Outside defects** (regressions with no culprit) are grouped by first bad commit and appear
//!   when that commit's tip was first seen (`tips.seen`), else at the earliest regression
//!   ticket's creation; a group with neither time is dropped.
//! - **Kinds.** A tip-caught or outside defect takes the outcome of a `fix_outcomes` row of
//!   source `regression` whose ticket is one of its regression tickets. Otherwise, and for every
//!   gate-caught defect, the kind is drawn from the family's shares of `fix_outcomes` outcomes,
//!   pooled over every family when the family has fewer than ten. With no outcomes at all the
//!   kind is `product`, the kind that matters for escapes, so a snapshot without outcomes
//!   overstates escapes rather than hiding them.
//! - **Fit window.** The flake rates and the kind shares (below) read only records before
//!   `sim.fit_to`: the snapshot's warm-up start to the end of the calibration window by default.
//!   The defects themselves are the history of the replayed window, not a fit: a historical
//!   replay of the held-out days replays the held-out defects by design, and a saturated run
//!   never reads them as parameters.
//! - **Flake rates** are the check's `flakes` rows over its runs in `check_days`, over the fit
//!   window including warm-up. A check with flakes but no recorded runs gets rate 0, because
//!   no denominator exists.

use std::collections::{BTreeMap, BTreeSet};

use crate::events::{DefectId, TicketId};
use crate::rng::Rng;
use crate::snapshot::{Command, Snapshot};
use crate::time::SimTime;

use super::{Defect, Kind, Origin};

/// Fewer outcomes than this in a family and its kind is drawn from every family's outcomes.
const MIN_FAMILY_OUTCOMES: u32 = 10;

/// The defects of `snapshot`, in a fixed order: gate-caught, then tip-caught, then outside.
/// Draws for kinds and detector keeps come from `rng`.
pub(super) fn defects(
    snapshot: &Snapshot,
    families: &BTreeMap<String, String>,
    fit_to: SimTime,
    rng: &mut Rng,
) -> Vec<Defect> {
    let tickets: BTreeMap<&str, TicketId> = snapshot
        .tickets
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), TicketId(i as u32)))
        .collect();
    let kinds = KindShares::new(snapshot, families, fit_to);
    let mut out = Vec::new();
    gate_caught(snapshot, &tickets, &kinds, rng, &mut out);
    regressions(snapshot, families, &tickets, &kinds, rng, &mut out);
    out
}

/// Each check's family, from `checks` and then `failures` for checks no longer listed.
pub(super) fn families(snapshot: &Snapshot) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for failure in &snapshot.failures {
        out.insert(failure.check_name.clone(), failure.family.clone());
    }
    for check in &snapshot.checks {
        out.insert(check.name.clone(), check.family.clone());
    }
    out
}

/// Each check's spurious failure rate per run.
pub(super) fn flake_rates(snapshot: &Snapshot, fit_to: SimTime) -> BTreeMap<String, f64> {
    // `check_days` are whole days, so the day `fit_to` falls in is the first one left out.
    let last_day = fit_to.timestamp().day();
    let mut runs: BTreeMap<&str, u64> = BTreeMap::new();
    for day in snapshot
        .check_days
        .iter()
        .filter(|d| d.day.as_str() < last_day.as_str())
    {
        *runs.entry(day.check_name.as_str()).or_default() += u64::from(day.runs);
    }
    let mut flakes: BTreeMap<&str, u64> = BTreeMap::new();
    for flake in snapshot
        .flakes
        .iter()
        .filter(|f| SimTime::from_timestamp(f.at) < fit_to)
    {
        *flakes.entry(flake.check_name.as_str()).or_default() += 1;
    }
    flakes
        .into_iter()
        .filter_map(|(check, n)| {
            let runs = *runs.get(check)?;
            (runs > 0).then(|| (check.to_owned(), (n as f64 / runs as f64).min(1.0)))
        })
        .collect()
}

fn new_defect(
    out: &[Defect],
    origin: Origin,
    landing: Option<TicketId>,
    kind: Kind,
    family: String,
    detectors: BTreeSet<String>,
    rng: &mut Rng,
) -> Defect {
    let mut defect = Defect::new(DefectId(out.len() as u32), origin, kind, family);
    defect.landing = landing;
    defect.detectors = detectors.into_iter().map(|c| (c, rng.next_f64())).collect();
    defect
}

fn is_gate(command: &Command) -> bool {
    command.class == "land" || command.verb == "land"
}

fn gate_caught(
    snapshot: &Snapshot,
    tickets: &BTreeMap<&str, TicketId>,
    kinds: &KindShares,
    rng: &mut Rng,
    out: &mut Vec<Defect>,
) {
    // Non-flaky failed checks by command, then by family.
    let mut failed: BTreeMap<i64, BTreeMap<&str, BTreeSet<&str>>> = BTreeMap::new();
    for f in snapshot.failures.iter().filter(|f| !f.flaky) {
        failed
            .entry(f.command)
            .or_default()
            .entry(f.family.as_str())
            .or_default()
            .insert(f.check_name.as_str());
    }
    let mut gates: BTreeMap<&str, Vec<&Command>> = BTreeMap::new();
    for command in snapshot.commands.iter().filter(|c| is_gate(c)) {
        if let Some(ticket) = &command.ticket {
            gates.entry(ticket.as_str()).or_default().push(command);
        }
    }
    let empty = BTreeMap::new();
    for (ticket, mut list) in gates {
        let Some(&landing) = tickets.get(ticket) else {
            continue;
        };
        list.sort_by_key(|c| (c.started, c.id));
        for pair in list.windows(2) {
            let this = failed.get(&pair[0].id).unwrap_or(&empty);
            let next = failed.get(&pair[1].id).unwrap_or(&empty);
            for (family, checks) in this {
                if next.contains_key(family) {
                    continue;
                }
                let kind = kinds.draw(family, rng);
                let detectors = checks.iter().map(|c| (*c).to_owned()).collect();
                let defect = new_defect(
                    out,
                    Origin::Gate,
                    Some(landing),
                    kind,
                    (*family).to_owned(),
                    detectors,
                    rng,
                );
                out.push(defect);
            }
        }
    }
}

fn regressions(
    snapshot: &Snapshot,
    families: &BTreeMap<String, String>,
    tickets: &BTreeMap<&str, TicketId>,
    kinds: &KindShares,
    rng: &mut Rng,
    out: &mut Vec<Defect>,
) {
    // Groups in order of first appearance: (culprit, first bad) -> row indexes.
    let mut order: Vec<(Option<&str>, &str)> = Vec::new();
    let mut groups: BTreeMap<(Option<&str>, &str), Vec<usize>> = BTreeMap::new();
    for (i, r) in snapshot.regressions.iter().enumerate() {
        let culprit = r
            .culprit_ticket
            .as_deref()
            .filter(|c| tickets.contains_key(c));
        let key = (culprit, r.first_bad.as_str());
        let rows = groups.entry(key).or_default();
        if rows.is_empty() {
            order.push(key);
        }
        rows.push(i);
    }
    // Culprit-caught first, then outside, each in order of first appearance.
    order.sort_by_key(|(culprit, _)| culprit.is_none());
    let seen: BTreeMap<&str, SimTime> = snapshot
        .tips
        .iter()
        .map(|t| (t.commit_sha.as_str(), SimTime::from_timestamp(t.seen)))
        .collect();
    for key in order {
        let (culprit, first_bad) = key;
        let rows: Vec<_> = groups[&key]
            .iter()
            .map(|&i| &snapshot.regressions[i])
            .collect();
        let mut detectors: BTreeSet<String> = rows.iter().map(|r| r.check_name.clone()).collect();
        if culprit.is_some() {
            detectors.extend(tip_failures(snapshot, first_bad));
        }
        let family = families
            .get(&rows[0].check_name)
            .cloned()
            .unwrap_or_default();
        let repair: BTreeSet<&str> = rows.iter().map(|r| r.ticket.as_str()).collect();
        let kind = snapshot
            .fix_outcomes
            .iter()
            .find(|o| o.source == "regression" && repair.contains(o.ticket.as_str()))
            .and_then(|o| Kind::parse(&o.outcome))
            .unwrap_or_else(|| kinds.draw(&family, rng));
        let (origin, landing, appears) = if let Some(c) = culprit {
            (Origin::Tip, Some(tickets[c]), None)
        } else {
            let created = rows
                .iter()
                .filter_map(|r| r.created.map(SimTime::from_timestamp))
                .min();
            let Some(at) = seen.get(first_bad).copied().or(created) else {
                continue;
            };
            (Origin::Outside, None, Some(at))
        };
        let mut defect = new_defect(out, origin, landing, kind, family, detectors, rng);
        defect.appears = appears;
        defect.fixed_by = tickets.get(rows[0].ticket.as_str()).copied();
        out.push(defect);
    }
}

/// The checks that failed, not as flakes, in tip verification at `commit`.
fn tip_failures(snapshot: &Snapshot, commit: &str) -> BTreeSet<String> {
    let commands: BTreeSet<i64> = snapshot
        .commands
        .iter()
        .filter(|c| c.class == "tip" && c.commit_sha.as_deref() == Some(commit))
        .map(|c| c.id)
        .collect();
    snapshot
        .failures
        .iter()
        .filter(|f| !f.flaky && commands.contains(&f.command))
        .map(|f| f.check_name.clone())
        .collect()
}

/// The shares of fix outcomes by family, and pooled.
struct KindShares {
    by_family: BTreeMap<String, BTreeMap<Kind, u32>>,
    pooled: BTreeMap<Kind, u32>,
}

impl KindShares {
    fn new(snapshot: &Snapshot, families: &BTreeMap<String, String>, fit_to: SimTime) -> Self {
        let mut by_family: BTreeMap<String, BTreeMap<Kind, u32>> = BTreeMap::new();
        let mut pooled = BTreeMap::new();
        for outcome in snapshot
            .fix_outcomes
            .iter()
            .filter(|o| SimTime::from_timestamp(o.at) < fit_to)
        {
            let Some(kind) = Kind::parse(&outcome.outcome) else {
                continue;
            };
            *pooled.entry(kind).or_default() += 1;
            if let Some(family) = families.get(&outcome.check_name) {
                *by_family
                    .entry(family.clone())
                    .or_default()
                    .entry(kind)
                    .or_default() += 1;
            }
        }
        KindShares { by_family, pooled }
    }

    /// A kind drawn from `family`'s shares (or the pooled shares); `product` with none.
    fn draw(&self, family: &str, rng: &mut Rng) -> Kind {
        let shares = self
            .by_family
            .get(family)
            .filter(|s| s.values().sum::<u32>() >= MIN_FAMILY_OUTCOMES)
            .unwrap_or(&self.pooled);
        let total: u32 = shares.values().sum();
        if total == 0 {
            return Kind::Product;
        }
        let mut pick = rng.below(u64::from(total));
        for (kind, &n) in shares {
            if pick < u64::from(n) {
                return *kind;
            }
            pick -= u64::from(n);
        }
        Kind::Product
    }
}
