//! What one tip verification round claims and what it reports (see "How long a round takes" in
//! `docs/ignite.md`).
//!
//! - **Claims sized by cost.** A round claims one family's checks from the hub in batches, by
//!   family and batch number, so two machines never run the same checks. Every machine must
//!   therefore cut the same batches. The hub answers `POST /tips/costs` with the costs and the
//!   claim length a round at that tip uses, frozen the first time any machine asks, and
//!   [`cut`] divides the family's checks from those alone. A batch holds about
//!   [`TipCosts::claim_seconds`] of recorded cost. A check with no recorded cost counts as the
//!   family's median; a family with none starts at [`UNMEASURED_BATCH`] checks a claim and
//!   doubles with each claim.
//! - **The tip budget.** A round runs the best-scored checks within `[tip] seconds` of running
//!   checks first, and moves `master` once they pass; the rest run afterwards
//!   ([`RoundBudget`]). See "Tip verification" in `docs/ignite.md`.
//! - **Where a round's time went.** Each round sends one [`TipRound`] when it ends. A round in
//!   which more than [`OVERHEAD_SHARE`] of the time went to listing families and Ignite's own
//!   work between commands, and that took at least [`SMALLEST_ROUND_S`], asks the hub for an
//!   improvement ticket naming the larger part ([`TipRound::overhead`]). Only listing that
//!   nothing else ran beside counts: families are listed, built and run at once, so a listing
//!   that overlaps a build delays nothing. Time spent waiting for
//!   cores is reported apart and never files a ticket: the round runs in the `tip` class, so it
//!   waits by design whenever landings or agents hold the cores, and nothing in the round can
//!   cut that wait.
//! - **How a culprit search ended.** A regression report says whether the search found one
//!   landing, ran out of runs, or never ran ([`CulpritSearch`]), so its ticket never presents a
//!   range as if it were the culprit.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::config::Os;
use crate::ids::{CheckName, Commit, Handle, MachineId};
use crate::protocol::hub::ResultKey;
use crate::time::Timestamp;

mod decisions;
pub use decisions::{CheckDecision, Decision, ROUND_DECISION_LIMIT};
mod budget;
pub use budget::RoundBudget;
pub(crate) mod select;
pub use select::{Selection, ToRun, select};
mod ends;
pub use ends::{ENDS_KEPT, ENDS_REPORTED, TipRoundEnd, TipRoundsWithoutVerdict};
mod spans;
pub use spans::{FamilySpan, MERGE_GAP_S, SPANS_PER_FAMILY, SpanPhase, merge_spans};

/// How long a tip round may go without progress before it is considered stalled.
pub const TIP_STALL_SECONDS: u64 = 20 * 60;

/// The daemon-owned verification round still running when a machine sent its heartbeat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipActivity {
    pub commit: Commit,
    pub handle: Handle,
    /// Last progress observed by the daemon's verb watchdog. A heartbeat alone does not move it.
    pub progress_at: Timestamp,
}

/// The commit that automatic verification rounds share across machines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipCandidate {
    pub commit: Commit,
    /// A round found a failure or a blocker that a new landing might fix.
    pub retry_on_new_tip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<TipFallback>,
}

impl TipCandidate {
    /// A staging tip selected for ordinary verification.
    pub fn staging(commit: Commit) -> Self {
        Self {
            commit,
            retry_on_new_tip: false,
            fallback: None,
        }
    }

    /// An earlier landing selected because a descendant failed verification.
    pub fn ancestor(commit: Commit, failed_descendant: Commit) -> Self {
        Self {
            commit,
            retry_on_new_tip: false,
            fallback: Some(TipFallback::Checking { failed_descendant }),
        }
    }

    /// Return to the original failed tip after earlier candidates settled.
    pub fn exhausted(commit: Commit) -> Self {
        Self {
            commit,
            retry_on_new_tip: true,
            fallback: Some(TipFallback::Exhausted),
        }
    }

    pub fn failed_descendant(&self) -> Option<&Commit> {
        match &self.fallback {
            Some(TipFallback::Checking { failed_descendant }) => Some(failed_descendant),
            _ => None,
        }
    }
}

/// Shared progress qualifying earlier landings after an attributed failure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipFallback {
    /// The selected commit predates this failed descendant and needs its own checks.
    Checking { failed_descendant: Commit },
    /// The candidate is back at the failed staging tip. Do not start the same search again.
    Exhausted,
}

/// Replace the candidate only if it still matches the read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipCandidateUpdate {
    pub expected: Option<TipCandidate>,
    pub replacement: TipCandidate,
    /// A new round replaces `expected` with a newer staging tip. The round on `expected` may
    /// not have reported its culprit search yet, so the hub files `expected`'s failed verdict
    /// itself. False when the round on `expected` moves the candidate on its own, after a
    /// revert or after finding the failure already repaired, which file no regression.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub superseding: bool,
}

/// The exact native result keys one platform's verifier put after the budget at a tip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipBudgetPlan {
    pub commit: Commit,
    pub platform: Os,
    pub after: Vec<ResultKey>,
}

/// The first scored split of the portable checks at a candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortableTipBudget {
    pub after: Vec<ResultKey>,
    /// The portable portion already charged to each platform's budget, including start-up.
    pub billions: f64,
}

/// The budget decisions verifiers share for one candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipSelection {
    pub commit: Commit,
    pub portable: PortableTipBudget,
    /// Exact keys each platform selected to run after promotion. An empty list is a decision.
    pub native: BTreeMap<Os, Vec<ResultKey>>,
}

/// The most deferred result keys in one selection page.
pub const TIP_SELECTION_PAGE_SIZE: usize = 8192;

/// The portable charge and the lengths of all partitions decided when a read starts.
/// A native platform with zero keys has still made its decision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipSelectionSummary {
    /// Changes when the portable decision is replaced, even if the same commit returns.
    pub snapshot: String,
    pub portable_billions: f64,
    pub portable_keys: usize,
    pub native_keys: BTreeMap<Os, usize>,
}

/// Fixes the portable decision and the first platform's decision together, or adds a
/// platform's decision using the portable budget that was already fixed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipSelectionUpdate {
    pub commit: Commit,
    pub portable: Option<PortableTipBudget>,
    pub platform: Option<Os>,
    pub native_after: Vec<ResultKey>,
}

impl TipSelectionUpdate {
    /// Adds only a previously undecided partition of this candidate's budget.
    pub fn apply(&self, current: Option<TipSelection>) -> Option<TipSelection> {
        let mut selection = match (current, &self.portable) {
            (Some(selection), None) => selection,
            (None, Some(portable)) => TipSelection {
                commit: self.commit.clone(),
                portable: portable.clone(),
                native: BTreeMap::new(),
            },
            _ => return None,
        };
        if let Some(platform) = self.platform {
            if selection.native.contains_key(&platform) {
                return None;
            }
            selection.native.insert(platform, self.native_after.clone());
        }
        Some(selection)
    }
}

/// The commits that bound a platform's unverified changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeferredPlatform {
    /// The first tip ready to advance with a deferral.
    pub since: Commit,
    /// Where master was before that deferral, for the returning round's culprit search.
    pub last_good: Commit,
    /// Families that still owe verification across this gap. Empty means the whole platform was
    /// deferred (for example, while the platform was off, checks-only or waited).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub families: BTreeSet<String>,
    /// When each of `families` was first left unverified on this gap. A family with no entry
    /// (a record written before this field, or a family a returning platform still owes) counts
    /// as owed for longer than [`OWED_LIMIT_S`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub owed_since: BTreeMap<String, Timestamp>,
    /// How far the sweep of each of `families` has got: the last of the family's checks, in
    /// name order, such that it and every check before it have passed on this platform at
    /// some tip since the family's sweep began. Rounds run the checks after it first, and the
    /// family stops being owed when every check after it has passed too. A family with no
    /// entry starts from its first check. Without this, a family whose result keys change at
    /// every tip had to pass in full at one tip: the macOS `client-interface` family, about
    /// 163,000 checks, then stayed owed for days.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub swept: BTreeMap<String, CheckName>,
}

/// How long a family may stay owed on a platform before its checks past the tip budget run to
/// the end even when a newer `staging` tip arrives. Without this, families too expensive to fit
/// the budget were cut short by every new tip: on 2026-12-03 six macOS families (the native
/// builds, the interface replays, the counts and the daemon's platform tests) had been owed for
/// two days and about 477 landings.
pub const OWED_LIMIT_S: f64 = 24.0 * 60.0 * 60.0;

/// How old a check's newest result may be, at a round's start, before the round runs it before
/// `master` moves even though it scored past the budget. Such checks take at most a quarter of
/// the budget, oldest first ([`RoundBudget::stale`]). Without this, a portable check that
/// scores far below the others, whose inputs change at every tip, went unrun while landings
/// flowed: the checks past the budget run only after `master` moves, and a newer tip ends that
/// part of the round. On 2026-12-10 one such check had no result for 15 hours while about 100
/// landings changed its inputs, and was found broken only after landings had been frozen.
pub const STALE_S: f64 = 6.0 * 60.0 * 60.0;

/// The age at which a check's newest result counts as stale, in place of [`STALE_S`], while
/// `master` is held back (`[tip] held_minutes`). A held-back `master` is waiting for the last
/// failure to be found, so every hour a broken check goes unrun lengthens the hold. On
/// 2026-12-11, while `master` was held, `client-autoplay:70/forgetful-fish/0` broke at a
/// landing at 7:04 PM Pacific. Its newest result was a pass at 5:50 PM, less than six hours
/// old, so no round ran it before `master` moved until about 1:00 AM, and it was fixed 11
/// minutes after that run. It was the last failure holding `master` back.
pub const HELD_STALE_S: f64 = 2.0 * 60.0 * 60.0;

impl DeferredPlatform {
    /// The families owed for at least [`OWED_LIMIT_S`] at `now`.
    pub fn overdue(&self, now: Timestamp) -> BTreeSet<&str> {
        self.families
            .iter()
            .filter(|family| {
                self.owed_since
                    .get(*family)
                    .is_none_or(|since| now.seconds_since(*since) >= OWED_LIMIT_S)
            })
            .map(String::as_str)
            .collect()
    }

    /// `families`, each with how long it has been owed, oldest first: `counts (2 days)`.
    fn owed_list(&self, now: Timestamp) -> String {
        let mut owed: Vec<(Option<Timestamp>, &str)> = self
            .families
            .iter()
            .map(|family| (self.owed_since.get(family).copied(), family.as_str()))
            .collect();
        owed.sort();
        owed.iter()
            .map(|(since, family)| match since {
                Some(since) => format!("{family} ({})", age(now.seconds_since(*since))),
                None => format!("{family} (over a day)"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// A duration in whole minutes, hours or days.
fn age(seconds: f64) -> String {
    let (count, unit) = if seconds >= 2.0 * 86_400.0 {
        (seconds / 86_400.0, "days")
    } else if seconds >= 2.0 * 3_600.0 {
        (seconds / 3_600.0, "hours")
    } else {
        (seconds.max(0.0) / 60.0, "minutes")
    };
    format!("{} {unit}", count.floor())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformVerification {
    pub through: Commit,
    /// Empty when this platform verified the tip at `through`.
    pub deferred: Option<DeferredPlatform>,
}

/// `GET /tips/coverage`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TipCoverage {
    pub platforms: BTreeMap<Os, PlatformVerification>,
    /// Machines on platforms where every registered machine is off.
    pub off_machines: BTreeMap<Os, Vec<String>>,
    /// Machines on platforms where no registered machine can verify tips: each is off, has sent
    /// no heartbeat for half an hour, or has a stuck trees drive. Includes `off_machines`.
    pub unavailable_machines: BTreeMap<Os, Vec<String>>,
    /// Platforms the fleet verifies tips on that have no registered machine. Nothing can close
    /// their gap, so `warnings` says nothing about them until a machine registers.
    pub unregistered: std::collections::BTreeSet<Os>,
}

impl TipCoverage {
    /// One line per platform with a gap, naming what keeps it open: the machines that cannot
    /// run, or the families still owed and for how long.
    pub fn warnings(&self, now: Timestamp) -> impl Iterator<Item = String> + '_ {
        self.lines(now).map(|(_, line)| line)
    }

    /// The lines of `warnings` that name a machine a person can turn on or fix.
    pub fn machine_warnings(&self, now: Timestamp) -> impl Iterator<Item = String> + '_ {
        self.lines(now)
            .filter_map(|(machine, line)| machine.then_some(line))
    }

    /// The lines of `warnings` that only report families still owed, which tip rounds and the
    /// tip budget work off without a person.
    pub fn owed_warnings(&self, now: Timestamp) -> impl Iterator<Item = String> + '_ {
        self.lines(now)
            .filter_map(|(machine, line)| (!machine).then_some(line))
    }

    /// Each warning, with whether it names machines.
    fn lines(&self, now: Timestamp) -> impl Iterator<Item = (bool, String)> + '_ {
        self.platforms
            .iter()
            .filter(|(platform, _)| !self.unregistered.contains(platform))
            .filter_map(move |(platform, verification)| {
                let gap = verification.deferred.as_ref()?;
                let since = &gap.since;
                let names = |machines: &Vec<String>| {
                    let verb = if machines.len() == 1 { "is" } else { "are" };
                    (machines.join(", "), verb)
                };
                Some(if let Some(machines) = self.off_machines.get(platform) {
                    let (names, verb) = names(machines);
                    let line =
                        format!("{platform} checks have not run since {since}: {names} {verb} off");
                    (true, line)
                } else if let Some(machines) = self.unavailable_machines.get(platform) {
                    let (names, _) = names(machines);
                    let line = format!(
                        "{platform} checks have not run since {since}: no {platform} machine \
                         can verify tips ({names}: off, silent for 30 minutes or stuck)"
                    );
                    (true, line)
                } else if gap.families.is_empty() {
                    (
                        false,
                        format!("{platform} checks have been unverified since {since}"),
                    )
                } else {
                    let line = format!(
                        "{platform} checks have been unverified since {since}: owed by {}",
                        gap.owed_list(now)
                    );
                    (false, line)
                })
            })
    }
}

/// `POST /tips/coverage/update`: replace a platform's coverage only if it still matches the read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipCoverageUpdate {
    pub platform: Os,
    /// The candidate's manifests or its verifier's budget defer individual checks.
    /// Without this flag the hub verifies that the fleet is still deferring the whole platform.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub checks_deferred: bool,
    pub expected: Option<PlatformVerification>,
    pub replacement: PlatformVerification,
}

/// How many checks the first claim of a family with no recorded cost holds. Each later claim
/// of that family holds twice as many as the one before.
pub const UNMEASURED_BATCH: usize = 50;

/// The share of a round's time that may go to listing and to Ignite's own work between
/// commands before the round asks for an improvement ticket.
pub const OVERHEAD_SHARE: f64 = 0.10;

/// A round shorter than this files nothing, whatever its shares.
pub const SMALLEST_ROUND_S: f64 = 120.0;

/// `POST /tips/costs`: the costs to cut one family's batches by at one tip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipCostsRequest {
    pub commit: Commit,
    pub family: String,
    /// The asking machine's `tip.claim_seconds`. The first request for a tip and family fixes
    /// it, with the costs, for every machine.
    pub claim_seconds: f64,
}

/// The reply to `POST /tips/costs`, the same for every request about one tip and family.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TipCosts {
    pub claim_seconds: f64,
    /// Each check of the family the hub has a recorded cost for, in CPU seconds: the median of
    /// its recent costs, each an equal share of one command with the family's start-up taken
    /// out. The hub shortens `claim_seconds` by the start-up.
    pub costs: BTreeMap<String, f64>,
}

/// The most frozen costs the hub includes in one page.
pub const TIP_COSTS_PAGE_SIZE: usize = 65_536;

/// A cost request with optional pagination. Without `limit` the hub answers in the original
/// unpaged format. An older hub ignores both pagination fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipCostsPageRequest {
    #[serde(flatten)]
    pub request: TipCostsRequest,
    pub limit: Option<usize>,
    pub after: Option<TipCostsCursor>,
}

/// Identifies the last check in a page and the frozen snapshot it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipCostsCursor {
    pub check: CheckName,
    pub frozen_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipCostsPage {
    #[serde(flatten)]
    pub costs: TipCosts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_after: Option<TipCostsCursor>,
}

impl TipCosts {
    /// Costs that cut every family as one nobody has measured. A round that cannot reach the
    /// hub uses these, which every machine in the same position cuts alike.
    pub fn unmeasured(claim_seconds: f64) -> Self {
        Self {
            claim_seconds,
            costs: BTreeMap::new(),
        }
    }

    /// The CPU seconds `names` should take, each check at its recorded cost or, without one, at
    /// the median of those recorded among `names`, as [`cut`] counts them. `None` when none of
    /// them has a recorded cost.
    pub fn total(&self, names: &[CheckName]) -> Option<f64> {
        let median = self.median(names)?;
        Some(
            names
                .iter()
                .map(|name| {
                    self.costs
                        .get(name.as_str())
                        .copied()
                        .filter(|cost| cost.is_finite() && *cost >= 0.0)
                        .unwrap_or(median)
                })
                .sum(),
        )
    }

    /// The median of the recorded costs among `names`, or `None` when none is recorded.
    fn median(&self, names: &[CheckName]) -> Option<f64> {
        let mut known: Vec<f64> = names
            .iter()
            .filter_map(|name| self.costs.get(name.as_str()).copied())
            .filter(|cost| cost.is_finite() && *cost >= 0.0)
            .collect();
        if known.is_empty() {
            return None;
        }
        known.sort_by(f64::total_cmp);
        Some(known[known.len() / 2])
    }
}

/// Cuts one family's checks into batches, in the order given, which callers sort by name. The
/// cut depends only on `names` and `costs`, so every machine that lists the same checks and is
/// given the same costs cuts the same batches. Each batch holds at least one check.
pub fn cut(names: &[CheckName], costs: &TipCosts) -> Vec<Vec<CheckName>> {
    let Some(median) = costs.median(names) else {
        let mut batches = Vec::new();
        let mut size = UNMEASURED_BATCH;
        let mut rest = names;
        while !rest.is_empty() {
            let (batch, after) = rest.split_at(size.min(rest.len()));
            batches.push(batch.to_vec());
            rest = after;
            size = size.saturating_mul(2);
        }
        return batches;
    };
    let mut batches = Vec::new();
    let mut batch = Vec::new();
    let mut total = 0.0;
    for name in names {
        let cost = costs
            .costs
            .get(name.as_str())
            .copied()
            .filter(|cost| cost.is_finite() && *cost >= 0.0)
            .unwrap_or(median);
        batch.push(name.clone());
        total += cost;
        if total >= costs.claim_seconds {
            batches.push(std::mem::take(&mut batch));
            total = 0.0;
        }
    }
    if !batch.is_empty() {
        batches.push(batch);
    }
    batches
}

/// One finished tip verification round, as the daemon that ran it measured it with the `Clock`
/// trait (`POST /tips/rounds`). Times are seconds summed over every family the round ran, so
/// with families running at once they can add up to more than the round's wall time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipRound {
    pub commit: Commit,
    pub machine: MachineId,
    /// When the round ended.
    pub at: Timestamp,
    /// The round's wall time, from listing the tip to its verdict.
    pub wall_s: f64,
    /// Host suspend time within the round. Absent on executables that did not measure it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_s: Option<f64>,
    /// Checks the round ran, counting each rerun once.
    pub ran: u32,
    /// Checks the result cache answered.
    pub cached: u32,
    /// Time the check commands ran, apart from waiting for cores.
    pub checks_s: f64,
    /// Time the families' `list` commands ran, summed over families listed at once.
    pub listing_s: f64,
    /// Wall time during which some family's `list` command ran and no check command and no
    /// build did: the listing the round waited on. Listing that overlaps a build or another
    /// family's checks costs the round nothing, so only this part counts towards
    /// [`TipRound::overhead`]. `None` from a daemon built before it was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing_alone_s: Option<f64>,
    /// Time spent making build products current, waiting for them included.
    pub building_s: f64,
    /// Time commands waited for cores before they started.
    pub waiting_s: f64,
    /// How the round split its checks by the tip budget; `None` from a daemon built before the
    /// budget.
    #[serde(default)]
    pub budget: Option<RoundBudget>,
    /// Exact initial decisions retained for a bounded set of listed checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<CheckDecision>,
    /// Each family's phases over the round, merged as [`merge_spans`] says. Empty from a daemon
    /// built before they were recorded.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<FamilySpan>,
}

/// A part of a round's time that Ignite could cut: neither running checks, nor building, nor
/// waiting for cores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overhead {
    Listing,
    /// Everything else: keying checks, asking the hub, claiming batches.
    Other,
}

impl Overhead {
    /// The part in words, as the improvement ticket names it.
    pub fn words(self) -> &'static str {
        match self {
            Overhead::Listing => "listing families",
            Overhead::Other => "Ignite's own work between commands",
        }
    }
}

impl TipRound {
    /// The round's time not accounted for by commands and builds: its wall time beyond the
    /// sum of the measured parts, or zero when families running at once add up to more.
    pub fn other_s(&self) -> f64 {
        (self.awake_s() - self.checks_s - self.listing_s - self.building_s - self.waiting_s)
            .max(0.0)
    }

    fn awake_s(&self) -> f64 {
        (self.wall_s - self.sleep_s.unwrap_or(0.0)).max(0.0)
    }

    /// The sum of time the round could spend working, waiting, or both.
    pub fn total_s(&self) -> f64 {
        self.checks_s + self.listing_s + self.building_s + self.waiting_s + self.other_s()
    }

    /// The larger of listing and Ignite's own work, and its share of the round, when the two
    /// come to more than [`OVERHEAD_SHARE`] of a round of at least [`SMALLEST_ROUND_S`].
    /// `None` otherwise.
    ///
    /// Listing counts only while nothing else of the round ran ([`TipRound::listing_alone_s`]),
    /// as a share of the round's wall time. The summed `listing_s` once filed a ticket every
    /// hour or so: 3.4 minutes of `list` commands, mostly beside builds, were 13% of the 26.2
    /// minutes the parts added up to, although the round took 19.8 minutes and may not have
    /// waited on any listing. A record from before the measure falls back to the summed time
    /// over the summed parts.
    ///
    /// Waiting for cores is left out. The round's commands ask for cores in the `tip` class,
    /// which yields to `land` and `agent` by design, so a round that runs beside landings
    /// waits whatever the round does. The wait still shows in [`TipRound::summary`].
    pub fn overhead(&self) -> Option<(Overhead, f64)> {
        let (listing, whole) = match self.listing_alone_s {
            Some(alone) => (alone, self.awake_s()),
            None => (self.listing_s, self.total_s()),
        };
        if self.awake_s() < SMALLEST_ROUND_S || whole <= 0.0 {
            return None;
        }
        let parts = [
            (Overhead::Listing, listing),
            (Overhead::Other, self.other_s()),
        ];
        let overhead: f64 = parts.iter().map(|(_, s)| s).sum();
        if overhead / whole <= OVERHEAD_SHARE {
            return None;
        }
        let (largest, seconds) = parts
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((Overhead::Other, 0.0));
        Some((largest, seconds / whole))
    }

    /// The round's figures in one line, in minutes, as `ignite status` and the dashboard show
    /// them.
    pub fn summary(&self) -> String {
        let minutes = |seconds: f64| format!("{:.1}", seconds / 60.0);
        let listing = match self.listing_alone_s {
            Some(alone) => format!(
                "{} listing ({} with nothing else running)",
                minutes(self.listing_s),
                minutes(alone)
            ),
            None => format!("{} listing", minutes(self.listing_s)),
        };
        let sleep = self
            .sleep_s
            .filter(|seconds| *seconds > 0.0)
            .map_or_else(String::new, |seconds| {
                format!(", {} asleep", minutes(seconds))
            });
        format!(
            "{} checks run, {} cached; minutes: {} checks, {listing}, {} building, {} waiting \
             for cores, {} other{sleep}, {} in all",
            self.ran,
            self.cached,
            minutes(self.checks_s),
            minutes(self.building_s),
            minutes(self.waiting_s),
            minutes(self.other_s()),
            minutes(self.wall_s),
        ) + &self
            .budget
            .as_ref()
            .map(|budget| format!("; {}", budget.summary()))
            .unwrap_or_default()
    }
}

/// The reply to `POST /tips/rounds`: the improvement ticket the round filed or found open, if
/// it asked for one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipRoundFiled {
    pub ticket: Option<String>,
    /// True when the ticket was filed for this round, false when an open one was reused.
    #[serde(default)]
    pub created: bool,
}

/// The reply to `GET /tips/rounds/last`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LastTipRound {
    pub round: Option<TipRound>,
}

/// How a culprit search ended, as a regression report carries it (see "Finding the culprit"
/// in `docs/ignite.md`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CulpritSearch {
    /// Only one landing between the commits could have changed the result, so it is the
    /// culprit, and nothing was run.
    OneCandidate,
    /// Running the check at commits between the candidates narrowed them to one landing.
    Bisected { runs: u32 },
    /// The search ended with several landings: `candidates` of them could have changed the
    /// result, and `why` says what stopped it. Zero candidates means the check also failed at
    /// the commit the search took as passing, so no landing in the range is the culprit.
    EndedEarly {
        runs: u32,
        candidates: u32,
        why: String,
    },
    /// No search ran, for the reason given; the report names the whole range since the last
    /// verified commit.
    NotRun { why: String },
}

impl CulpritSearch {
    /// The search in one sentence, as the regression ticket says it.
    pub fn words(&self) -> String {
        let runs = |runs: u32| {
            if runs == 1 {
                "1 run".to_owned()
            } else {
                format!("{runs} runs")
            }
        };
        match self {
            CulpritSearch::OneCandidate => {
                "the only landing in the range that could change the check's result; nothing \
                 was run"
                    .to_owned()
            }
            CulpritSearch::Bisected { runs: count } => {
                format!(
                    "found by running the check at earlier commits ({})",
                    runs(*count)
                )
            }
            // A search that found the check failing at its last good commit names no landing.
            CulpritSearch::EndedEarly {
                runs: count,
                candidates: 0,
                why,
            } => format!(
                "the search ended after {}, because {why}; no landing between the commits below \
                 is the culprit",
                runs(*count)
            ),
            CulpritSearch::EndedEarly {
                runs: count,
                candidates,
                why,
            } => format!(
                "the search ended early after {}, with {candidates} candidate landings, \
                 because {why}; the culprit is one of the landings between the commits below",
                runs(*count)
            ),
            CulpritSearch::NotRun { why } => format!(
                "no search ran, because {why}; the culprit is one of the commits between the \
                 commits below"
            ),
        }
    }
}

#[cfg(test)]
mod tests;
