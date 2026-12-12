//! The result cache: whether a check's result at one commit can be reused at a later one
//! (`docs/ignite.md`, "The result cache"). A result is reused when no landing between the two
//! changed the check's inputs.
//!
//! A landing affects a family when its files touch one of the family's inputs
//! ([`super::inputs`]). Within an affected family, each check is affected with the family's
//! measured probability. The draw is a pure function of the seed, a key and the check, so a
//! run's affected sets do not depend on the order in which parts ask. The key is the commit's
//! index when the tip part asks ([`ResultCache::cached`]), and the landing ticket's number when
//! the gate part plans a change before its commit exists (`CHANGE_KEY` in `gate::select`). The
//! two are independent draws: a ticket's gate may find a check affected that the tip round at
//! the ticket's commit finds cached, or the reverse. That is accepted, because the gate and the
//! tip ask different questions (the ticket's change against its base, and a commit against the
//! last run), and a shared key would need the gate to know its commit's index.
//!
//! Assumptions:
//!
//! - **The probability** for a family is the share of its checks that ran (rather than came
//!   from the cache) per gate or tip round in which the family ran, over the fit window (the snapshot's warm-up
//!   start to `sim.fit_to`, the end of the calibration window by default, whatever window a run
//!   measures):
//!   the runs of its checks in `check_days` rows of a gate or tip stage, divided by the number
//!   of `commands` of verb `land` or `tip` for the family times its checks that are not off in
//!   the snapshot (their state at extraction time, not at the warm-up's start: the snapshot
//!   keeps the state changes, but the denominator uses the final state of each check). Both
//!   counts cover the same whole days: `check_days` rows carry a `day` that is a UTC date, so
//!   the window is widened inward to whole UTC days, from the UTC day of its start through the
//!   day before the UTC day of its end, and commands are counted by the UTC day they started
//!   on. The window's Pacific boundaries differ from those by 7 or 8 hours. `failures` adds
//!   nothing to this count: a failed check also has its run in `check_days`.
//!   Only the days that `check_days` holds count, for the runs and for the `land` and `tip`
//!   commands alike. The hub's `check_run_days` began on 2026-12-10, so in the
//!   2026-11-26 to 2026-12-10 snapshot `check_days` holds that single day (276,923 rows) and no
//!   day of the default fit window (to 2026-12-08). Counting commands over the whole window
//!   against runs from one day gave every family 0 (it had commands) or 1 (it had none).
//!   A family with no such round, no checks, or no held day in the window has probability 1, so
//!   its checks never keep a result across a landing that touches the family. A fit window with
//!   no held day therefore gives every family 1: the snapshot says nothing about cache hits
//!   before 2026-12-10, and reading later days would leak the held-out window into the fit.
//! - A check's inputs are its family's: per-check inputs are not in the snapshot.
//! - **Results at the start.** A check with a recorded median cost (`checks.median_cost`, the
//!   median of its last runs) has a cached result when the run starts, which any landing of the
//!   run may affect; a check with none has never run and has no result. The hub kept results
//!   from before the snapshot, and without them every check that a round leaves until after
//!   `master` moves stays uncached for the whole run: in the 2026-11-26 snapshot, 285,999 of
//!   its 286,270 checks have a median cost, and about 245,000 of them, most of
//!   `client-interface`, were otherwise left uncached at every tip.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use ignite_core::inputs::ChangedPaths;

use super::inputs::Inputs;
use crate::events::CommitId;
use crate::rng::Rng;
use crate::snapshot::Snapshot;
use crate::time::SimTime;

/// A set of check names.
pub type CheckSet = BTreeSet<String>;

/// Each family's measured probability that a landing touching it affects one of its checks.
pub fn measure_probability(
    snapshot: &Snapshot,
    window: (SimTime, SimTime),
) -> BTreeMap<String, f64> {
    let (first_day, last_day) = (window.0.timestamp().day(), window.1.timestamp().day());
    // Only the days of the window that `check_days` holds count, for runs and for rounds alike.
    let held: BTreeSet<&str> = snapshot
        .check_days
        .iter()
        .map(|d| d.day.as_str())
        .filter(|d| *d >= first_day.as_str() && *d < last_day.as_str())
        .collect();
    let in_window = |t: SimTime| held.contains(t.timestamp().day().as_str());
    let mut rounds: BTreeMap<&str, u64> = BTreeMap::new();
    for c in &snapshot.commands {
        if (c.verb == "land" || c.verb == "tip")
            && in_window(SimTime::from_timestamp(c.started))
            && let Some(family) = c.family.as_deref()
        {
            *rounds.entry(family).or_default() += 1;
        }
    }
    let family: BTreeMap<&str, &str> = snapshot
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.family.as_str()))
        .collect();
    let mut counted: BTreeMap<&str, u64> = BTreeMap::new();
    for c in snapshot.checks.iter().filter(|c| c.state != "off") {
        *counted.entry(c.family.as_str()).or_default() += 1;
    }
    let mut runs: BTreeMap<&str, u64> = BTreeMap::new();
    for d in &snapshot.check_days {
        let stage = d.stage.as_str();
        if (stage.starts_with("gate") || stage.starts_with("tip"))
            && held.contains(d.day.as_str())
            && let Some(f) = family.get(d.check_name.as_str())
        {
            *runs.entry(f).or_default() += u64::from(d.runs);
        }
    }
    counted
        .iter()
        .map(|(f, checks)| {
            let rounds = rounds.get(f).copied().unwrap_or(0);
            let ran = runs.get(f).copied().unwrap_or(0);
            let p = if rounds == 0 {
                1.0
            } else {
                (ran as f64 / (rounds * checks) as f64).clamp(0.0, 1.0)
            };
            ((*f).to_owned(), p)
        })
        .collect()
}

/// The cache's view of `staging` and of where each check last ran.
///
/// A snapshot can hold hundreds of thousands of checks and a run a thousand landings, and a tip
/// round asks about every check, so the cache keeps its answers indexed: the landings that touch
/// each family, the first landing that can affect each check's newest result, and the checks with
/// no cached result at the newest landing ([`ResultCache::pending`]), which each landing updates
/// with its own draws.
#[derive(Debug, Default)]
pub struct ResultCache {
    seed: u64,
    inputs: Inputs,
    probability: BTreeMap<String, f64>,
    /// Each check's family.
    families: BTreeMap<String, String>,
    /// The checks of each family of `families`, in name order.
    members: BTreeMap<String, BTreeSet<String>>,
    /// The changed paths of each commit on `staging`, by index.
    changed: Vec<ChangedPaths>,
    /// For each family of `inputs`, the indexes of the commits that touch it, in order, so that
    /// a question about a range of landings visits only those that touch the family.
    touching: BTreeMap<String, Vec<u32>>,
    /// For each check with a result, the first landing that can affect it: the one after the
    /// commit its newest result was earned at, or 0 for a result from before the run.
    since: BTreeMap<String, u32>,
    /// The checks of `families` with no cached result at the newest commit noted.
    pending: BTreeSet<String>,
    /// For each check asked about by [`ResultCache::cached`], the first landing since its result
    /// that affected it, as far as it has looked.
    first_affected: RefCell<HashMap<String, Scanned>>,
}

/// How far [`ResultCache::cached`] has looked for a landing that affected a check's result.
#[derive(Clone, Copy, Debug)]
struct Scanned {
    /// The check's `since` when the search started; a newer result starts it again.
    since: u32,
    /// The landings before this one have been looked at.
    to: u32,
    /// The first landing from `since`, before `to`, that affected the check.
    hit: Option<u32>,
}

impl ResultCache {
    pub fn new(
        seed: u64,
        inputs: Inputs,
        probability: BTreeMap<String, f64>,
        families: BTreeMap<String, String>,
    ) -> Self {
        let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (check, family) in &families {
            members
                .entry(family.clone())
                .or_default()
                .insert(check.clone());
        }
        ResultCache {
            seed,
            inputs,
            probability,
            pending: families.keys().cloned().collect(),
            families,
            members,
            changed: Vec::new(),
            touching: BTreeMap::new(),
            since: BTreeMap::new(),
            first_affected: RefCell::new(HashMap::new()),
        }
    }

    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    /// The changed paths of every commit noted so far, by index.
    pub fn changed(&self) -> &[ChangedPaths] {
        &self.changed
    }

    /// The number of commits noted, as a landing index.
    fn noted(&self) -> u32 {
        u32::try_from(self.changed.len()).unwrap_or(u32::MAX)
    }

    /// Notes the next commit on `staging`, which changed `files`, and adds the checks it affects
    /// to [`ResultCache::pending`].
    pub fn note_commit(&mut self, files: &[String]) {
        let changed = ChangedPaths::new(files);
        let index = self.noted();
        for family in self.inputs.families.keys() {
            if self.inputs.family_touched(family, &changed) {
                self.touching.entry(family.clone()).or_default().push(index);
            }
        }
        self.changed.push(changed);
        let touched: Vec<&String> = self
            .members
            .keys()
            .filter(|family| self.family_touched(CommitId(index), family))
            .collect();
        let mut affected = Vec::new();
        for family in touched {
            if self.probability(family) <= 0.0 {
                continue;
            }
            for check in &self.members[family] {
                // A result earned at this commit or later is not affected by its landing.
                let earlier = self.since.get(check).is_none_or(|&since| since <= index);
                if earlier
                    && !self.pending.contains(check)
                    && self.draw(CommitId(index), family, check)
                {
                    affected.push(check.clone());
                }
            }
        }
        self.pending.extend(affected);
    }

    /// The landings from `from` up to `to`, both included, that touch an input of `family`, in
    /// order. An unknown family is touched by every landing, as [`Inputs::family_touched`] says.
    fn touching(&self, family: &str, from: u32, to: u32) -> Vec<u32> {
        let to = to.min(self.noted().saturating_sub(1));
        if self.changed.is_empty() || from > to {
            return Vec::new();
        }
        if !self.inputs.families.contains_key(family) {
            return (from..=to).collect();
        }
        let list = self.touching.get(family).map_or(&[][..], Vec::as_slice);
        let start = list.partition_point(|&c| c < from);
        let end = list.partition_point(|&c| c <= to);
        list[start..end].to_vec()
    }

    /// Adds a check the snapshot does not list, such as one an exploration family printed. It
    /// has no result yet.
    pub fn add_check(&mut self, check: &str, family: &str) {
        if let Some(old) = self.families.insert(check.to_owned(), family.to_owned())
            && let Some(names) = self.members.get_mut(&old)
        {
            names.remove(check);
        }
        self.members
            .entry(family.to_owned())
            .or_default()
            .insert(check.to_owned());
        if !self.since.contains_key(check) {
            self.pending.insert(check.to_owned());
        }
    }

    /// Whether the cache knows `check`'s family.
    pub fn knows(&self, check: &str) -> bool {
        self.families.contains_key(check)
    }

    /// Gives each of `checks` a result from before the run, which every landing of the run may
    /// affect.
    pub fn seed_results<'a>(&mut self, checks: impl IntoIterator<Item = &'a str>) {
        for check in checks {
            self.since.insert(check.to_owned(), 0);
            self.pending.remove(check);
        }
    }

    /// The checks the cache knows that have no cached result at `commit`, when it is the newest
    /// commit noted (or no commit is noted yet), in name order; `None` for an older commit.
    pub fn pending(&self, commit: CommitId) -> Option<&BTreeSet<String>> {
        (commit.0 + 1 >= self.noted()).then_some(&self.pending)
    }

    /// The probability that a landing touching `family` affects one of its checks.
    pub fn probability(&self, family: &str) -> f64 {
        self.probability.get(family).copied().unwrap_or(1.0)
    }

    /// Whether the landing at `landing` touches an input of `family`.
    pub fn family_touched(&self, landing: CommitId, family: &str) -> bool {
        if landing.0 >= self.noted() {
            return false;
        }
        if !self.inputs.families.contains_key(family) {
            return true;
        }
        self.touching
            .get(family)
            .is_some_and(|list| list.binary_search(&landing.0).is_ok())
    }

    /// The checks of `family`, among `checks`, that the landing at `landing` affects.
    pub fn affected<'a>(
        &self,
        landing: CommitId,
        family: &str,
        checks: impl IntoIterator<Item = &'a str>,
    ) -> CheckSet {
        match self.changed.get(landing.0 as usize) {
            Some(changed) => self.affected_by(landing.0, changed, family, checks),
            None => CheckSet::new(),
        }
    }

    /// The checks of `family`, among `checks`, that a change to `changed` affects, with the
    /// draws keyed by `key`: a commit's index, or another number for a change that is not on
    /// `staging` yet. Used by the simulator's gate part, which plans a landing before its commit
    /// exists.
    pub fn affected_by<'a>(
        &self,
        key: u32,
        changed: &ChangedPaths,
        family: &str,
        checks: impl IntoIterator<Item = &'a str>,
    ) -> CheckSet {
        if !self.inputs.family_touched(family, changed) {
            return CheckSet::new();
        }
        checks
            .into_iter()
            .filter(|check| self.draw(CommitId(key), family, check))
            .map(str::to_owned)
            .collect()
    }

    /// Records that `check` ran at `commit`, so its result is cached there.
    pub fn record_run(&mut self, check: &str, commit: CommitId) {
        let since = commit.0 + 1;
        self.since.insert(check.to_owned(), since);
        if !self.families.contains_key(check) {
            return;
        }
        let newest = self.noted().saturating_sub(1);
        if since > newest || self.clean(check, since, newest) {
            self.pending.remove(check);
        } else {
            self.pending.insert(check.to_owned());
        }
    }

    /// Whether `check` has a cached result at `commit`: it last ran at or before `commit`, and
    /// no landing since affected it.
    pub fn cached(&self, check: &str, commit: CommitId) -> bool {
        let Some(&since) = self.since.get(check) else {
            return false;
        };
        if since > commit.0 + 1 {
            return false;
        }
        let mut memo = self.first_affected.borrow_mut();
        let scanned = memo.entry(check.to_owned()).or_insert(Scanned {
            since,
            to: since,
            hit: None,
        });
        if scanned.since != since {
            *scanned = Scanned {
                since,
                to: since,
                hit: None,
            };
        }
        // Only noted landings are looked at, so a landing noted later is looked at then.
        let to = (commit.0 + 1).min(self.noted());
        if scanned.hit.is_none() && to > scanned.to {
            let family = self.families.get(check).map_or("", String::as_str);
            scanned.hit = self
                .touching(family, scanned.to, to - 1)
                .into_iter()
                .find(|&landing| self.draw(CommitId(landing), family, check));
            scanned.to = to;
        }
        scanned.hit.is_none_or(|hit| hit > commit.0)
    }

    /// Whether no landing from `from` up to `to` affected `check`.
    fn clean(&self, check: &str, from: u32, to: u32) -> bool {
        let family = self.families.get(check).map_or("", String::as_str);
        self.touching(family, from, to)
            .into_iter()
            .all(|landing| !self.draw(CommitId(landing), family, check))
    }

    /// Whether `check` reads the same inputs at commits `a` and `b`: no landing after the older
    /// and up to the newer affected it. Used by the simulator's tip part to find a result for a
    /// commit's exact inputs, as the hub's results are keyed by input hash.
    pub fn unchanged(&self, check: &str, a: CommitId, b: CommitId) -> bool {
        let (from, to) = (a.min(b), a.max(b));
        from == to || self.clean(check, from.0 + 1, to.0)
    }

    /// Whether `check` of the touched `family` is affected at `landing`.
    fn draw(&self, landing: CommitId, family: &str, check: &str) -> bool {
        // `chance` compares a draw in [0, 1) with the probability, so these need no draw.
        let p = self.probability(family);
        if p >= 1.0 {
            return true;
        }
        if p <= 0.0 {
            return false;
        }
        let name = format!("result-cache {} {check}", landing.0);
        Rng::stream(self.seed, &name).chance(self.probability(family))
    }

    /// One line per family with a measured probability.
    pub fn explain(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "result cache, share of a touched family's checks affected:"
        );
        for (family, p) in &self.probability {
            let _ = writeln!(out, "  {family}: {p:.3}");
        }
        out
    }
}
