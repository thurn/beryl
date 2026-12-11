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
//!   on. The window's Pacific boundaries differ from those by 7 or 8 hours. `failures` adds nothing to this count: a failed check also has its
//!   run in `check_days`. A family with no such round or no checks has probability 1, so its
//!   checks never keep a result across a landing that touches the family.
//! - A check's inputs are its family's: per-check inputs are not in the snapshot.

use std::collections::{BTreeMap, BTreeSet};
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
    let in_window = |t: SimTime| {
        let day = t.timestamp().day();
        day.as_str() >= first_day.as_str() && day.as_str() < last_day.as_str()
    };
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
            && d.day.as_str() >= first_day.as_str()
            && d.day.as_str() < last_day.as_str()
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
#[derive(Debug, Default)]
pub struct ResultCache {
    seed: u64,
    inputs: Inputs,
    probability: BTreeMap<String, f64>,
    /// Each check's family.
    families: BTreeMap<String, String>,
    /// The changed paths of each commit on `staging`, by index.
    changed: Vec<ChangedPaths>,
    /// The commit each check's newest result was earned at.
    last_run: BTreeMap<String, CommitId>,
}

impl ResultCache {
    pub fn new(
        seed: u64,
        inputs: Inputs,
        probability: BTreeMap<String, f64>,
        families: BTreeMap<String, String>,
    ) -> Self {
        ResultCache {
            seed,
            inputs,
            probability,
            families,
            changed: Vec::new(),
            last_run: BTreeMap::new(),
        }
    }

    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    /// The changed paths of every commit noted so far, by index.
    pub fn changed(&self) -> &[ChangedPaths] {
        &self.changed
    }

    /// Notes the next commit on `staging`, which changed `files`.
    pub fn note_commit(&mut self, files: &[String]) {
        self.changed.push(ChangedPaths::new(files));
    }

    /// Adds a check the snapshot does not list, such as one an exploration family printed.
    pub fn add_check(&mut self, check: &str, family: &str) {
        self.families.insert(check.to_owned(), family.to_owned());
    }

    /// The probability that a landing touching `family` affects one of its checks.
    pub fn probability(&self, family: &str) -> f64 {
        self.probability.get(family).copied().unwrap_or(1.0)
    }

    /// Whether the landing at `landing` touches an input of `family`.
    pub fn family_touched(&self, landing: CommitId, family: &str) -> bool {
        self.changed
            .get(landing.0 as usize)
            .is_some_and(|c| self.inputs.family_touched(family, c))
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
        self.last_run.insert(check.to_owned(), commit);
    }

    /// Whether `check` has a cached result at `commit`: it last ran at or before `commit`, and
    /// no landing since affected it.
    pub fn cached(&self, check: &str, commit: CommitId) -> bool {
        let Some(&ran) = self.last_run.get(check) else {
            return false;
        };
        ran <= commit && self.unchanged(check, ran, commit)
    }

    /// Whether `check` reads the same inputs at commits `a` and `b`: no landing after the older
    /// and up to the newer affected it. Used by the simulator's tip part to find a result for a
    /// commit's exact inputs, as the hub's results are keyed by input hash.
    pub fn unchanged(&self, check: &str, a: CommitId, b: CommitId) -> bool {
        let (from, to) = (a.min(b), a.max(b));
        let family = self.families.get(check).map_or("", String::as_str);
        (from.0 + 1..=to.0).all(|landing| {
            let landing = CommitId(landing);
            !(self.family_touched(landing, family) && self.draw(landing, family, check))
        })
    }

    /// Whether `check` of the touched `family` is affected at `landing`.
    fn draw(&self, landing: CommitId, family: &str, check: &str) -> bool {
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
