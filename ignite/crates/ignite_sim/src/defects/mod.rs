//! The simulator's `defects` part: latent defects that landings bring, the checks that detect them,
//! flaky failures and repairs.
//!
//! A defect is a fault that a set of checks (its detectors) fails on, every run, while a commit or
//! tree holds it. [`history`] builds them from the snapshot; this module follows each through the
//! run and answers the gate and tip parts' question "does this check fail here?".
//!
//! - A ticket's defects are introduced when its landing reaches `staging`. An outside defect (a
//!   regression with no culprit) is introduced at the tip of `staging` when its time comes.
//! - A defect is detected at the first run of a detector that holds it, at whatever stage that
//!   run is. A deleted check, a check of a family whose stage is `off`, and a check whose record
//!   is switched off detect nothing. With `checks.replace.<family>.detect = d`, each detector of
//!   that family is kept with probability `d`, from one draw per defect and detector made when
//!   the defect is created, so a later change of `d` keeps the same draws.
//! - A defect is fixed when its regression ticket lands (the recorded one, or a regression ticket
//!   the run filed for one of its detectors after it was detected), when the commit that
//!   brought it is reverted, or when the gate part calls [`Defects::fix`] after a fix loop.
//!   The landing of a regression ticket the run filed also closes its open regressions
//!   ([`State::close_regressions`]), so a later failure of the same check files again.
//! - A revert fixes only defects that a ticket's landing brought: an outside defect has no
//!   landing, so reverting the commit it was introduced at does not remove it.
//! - A run at an older commit can still fail on a defect fixed later; it is not logged as a
//!   detection, since the defect no longer exists when the run reports.
//! - A product defect held by a commit that `master` reaches is escaped. It stays until fixed.
//!   The pass that marks escapes runs when `master` moves and when a defect is introduced, so an
//!   outside defect that appears while `master` is the tip of `staging` escapes at once.
//! - A check fails spuriously on a run with its recorded flake rate, and the immediate rerun
//!   follows `ignite_core::verdict`.
//!
//! Assumptions beyond those [`history`] lists:
//!
//! - A commit holds every defect introduced at or before it and not fixed at or before it, since
//!   `staging` is linear and each commit builds on the last.
//! - A recorded repair ticket that lands fixes its defect even when the run never detected it:
//!   the replayed trace carries the fix, whatever filed the ticket.
//! - A recorded repair can land before the defect it fixes is introduced, when the run lands the
//!   culprit later than history did, or before an outside defect's time comes. The defect is then
//!   introduced and fixed at the same commit: the repair's code is already on `staging` when the
//!   culprit lands, so no commit holds the defect and it can neither be detected nor escape.
//!   History has no case of a fix written before its fault, so this is the only reading that
//!   keeps the repair's effect; leaving the defect unfixed would hold it until the window ends.
//! - An outside defect waits for the first commit on `staging` when none exists at its time.
//! - The run's checks absent from the check book are on: the book is filled by other parts, and
//!   a check it does not list cannot have been switched off.

mod history;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ignite_core::protocol::Outcome;
use ignite_core::verdict::{self, Next};
use serde::Serialize;

use crate::events::{CommitId, DefectId, Effects, Event, Logged, Part, Stage, TicketId};
use crate::rng::Rng;
use crate::scenario::{Scenario, StagePlace, StageRule};
use crate::snapshot::Snapshot;
use crate::state::{Landing, State};
use crate::time::SimTime;

/// What a defect's fix was, as `check_fix_outcomes` classifies fixes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Product,
    TestOnly,
    Harness,
    /// A check that broke with no product fault: a budget, a golden, a threshold.
    None,
}

impl Kind {
    pub fn parse(text: &str) -> Option<Kind> {
        match text {
            "product" => Some(Kind::Product),
            "test-only" => Some(Kind::TestOnly),
            "harness" => Some(Kind::Harness),
            "none" => Some(Kind::None),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Product => "product",
            Kind::TestOnly => "test-only",
            Kind::Harness => "harness",
            Kind::None => "none",
        }
    }
}

/// Where history caught a defect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// A landing gate failed and the ticket's next gate passed.
    Gate,
    /// Tip verification failed and found the culprit landing.
    Tip,
    /// A regression with no culprit: a cause outside any landing.
    Outside,
    /// A copy of another defect, for a synthetic ticket.
    Copy,
}

impl Origin {
    pub fn name(self) -> &'static str {
        match self {
            Origin::Gate => "gate",
            Origin::Tip => "tip",
            Origin::Outside => "outside",
            Origin::Copy => "copy",
        }
    }
}

/// One latent defect and where it is in its life.
#[derive(Clone, Debug, PartialEq)]
pub struct Defect {
    pub id: DefectId,
    pub origin: Origin,
    /// The ticket whose landing brings it; `None` for an outside defect.
    pub landing: Option<TicketId>,
    pub kind: Kind,
    /// The family of the check that caught it in history.
    pub family: String,
    /// The checks that fail while it is present, each with its draw in `[0, 1)` against
    /// `checks.replace.<family>.detect`.
    pub detectors: BTreeMap<String, f64>,
    /// For an outside defect, when it appears.
    pub appears: Option<SimTime>,
    /// The recorded ticket whose landing fixes it.
    pub fixed_by: Option<TicketId>,
    pub copy_of: Option<DefectId>,
    pub introduced: Option<SimTime>,
    /// The commit that brought it to `staging`.
    pub commit: Option<CommitId>,
    pub detected: Option<(SimTime, Stage)>,
    pub fixed: Option<SimTime>,
    /// The commit that fixed it on `staging` (a repair landing or a revert).
    pub fixed_at: Option<CommitId>,
    pub escaped: Option<SimTime>,
}

impl Defect {
    fn new(id: DefectId, origin: Origin, kind: Kind, family: String) -> Self {
        Defect {
            id,
            origin,
            landing: None,
            kind,
            family,
            detectors: BTreeMap::new(),
            appears: None,
            fixed_by: None,
            copy_of: None,
            introduced: None,
            commit: None,
            detected: None,
            fixed: None,
            fixed_at: None,
            escaped: None,
        }
    }

    /// Whether `commit` holds this defect.
    pub fn on(&self, commit: CommitId) -> bool {
        self.commit.is_some_and(|c| c <= commit) && self.fixed_at.is_none_or(|f| f > commit)
    }
}

/// What a check runs on: a commit of `staging`, or a ticket's tree on top of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Commit(CommitId),
    Tree {
        base: Option<CommitId>,
        ticket: TicketId,
    },
}

/// The defects part.
#[derive(Debug)]
pub struct Defects {
    /// Every defect; `DefectId(i)` is at index `i`.
    list: Vec<Defect>,
    /// Each ticket's defects as history recorded them, for copies.
    recorded: BTreeMap<TicketId, Vec<DefectId>>,
    /// Each ticket's defects not yet on `staging`.
    pending: BTreeMap<TicketId, Vec<DefectId>>,
    /// Outside defects not yet introduced, in order of time.
    outside: Vec<DefectId>,
    families: BTreeMap<String, String>,
    flake_rates: BTreeMap<String, f64>,
    rng: Rng,
    /// Commits of `staging` already handled.
    seen_commits: usize,
    master: Option<CommitId>,
    /// The checks of each regression ticket the run filed.
    repairs: BTreeMap<TicketId, BTreeSet<String>>,
    /// Defects whose recorded repair landed before they were introduced.
    repaired_early: BTreeSet<DefectId>,
    /// A defect was introduced since the last pass for escapes.
    introduced: bool,
}

impl Defects {
    pub fn new(snapshot: &Snapshot, scenario: &Scenario, seed: u64) -> Self {
        let fit_to = scenario
            .fit_to()
            .unwrap_or(SimTime::from_timestamp(snapshot.meta.window_to));
        let mut rng = Rng::stream(seed, "defects");
        let families = history::families(snapshot);
        let defects = history::defects(snapshot, &families, fit_to, &mut rng);
        Self::from_defects(
            defects,
            families,
            history::flake_rates(snapshot, fit_to),
            rng,
        )
    }

    /// The part for `defects` (`DefectId(i)` at index `i`), the checks' families and flake
    /// rates, with draws from `rng`. [`Defects::new`] builds the defects from the snapshot
    /// and calls this; the simulator's tests call it with defects they write.
    pub fn from_defects(
        defects: Vec<Defect>,
        families: BTreeMap<String, String>,
        flake_rates: BTreeMap<String, f64>,
        rng: Rng,
    ) -> Self {
        let mut recorded: BTreeMap<TicketId, Vec<DefectId>> = BTreeMap::new();
        let mut outside = Vec::new();
        for d in &defects {
            match d.landing {
                Some(ticket) => recorded.entry(ticket).or_default().push(d.id),
                None => outside.push(d.id),
            }
        }
        outside.sort_by_key(|id| (defects[id.0 as usize].appears, *id));
        Defects {
            pending: recorded.clone(),
            recorded,
            outside,
            flake_rates,
            families,
            list: defects,
            rng,
            seen_commits: 0,
            master: None,
            repairs: BTreeMap::new(),
            repaired_early: BTreeSet::new(),
            introduced: false,
        }
    }

    /// Every defect, in id order.
    pub fn all(&self) -> &[Defect] {
        &self.list
    }

    pub fn get(&self, id: DefectId) -> &Defect {
        &self.list[id.0 as usize]
    }

    /// Escaped product defects, in id order.
    pub fn escaped(&self) -> impl Iterator<Item = &Defect> {
        self.list.iter().filter(|d| d.escaped.is_some())
    }

    /// Whether `check` fails on a commit or tree carrying `defect`, under the scenario in force
    /// and the check records in `state`.
    pub fn detects(&self, state: &State, defect: DefectId, check: &str) -> bool {
        let defect = self.get(defect);
        let Some(&draw) = defect.detectors.get(check) else {
            return false;
        };
        let family = self.family(state, check, &defect.family);
        if !runs(state, check, family) {
            return false;
        }
        let keep = state
            .scenario
            .checks
            .replace
            .get(family)
            .and_then(|r| r.detect);
        keep.is_none_or(|d| draw < d)
    }

    /// The defects `subject` holds, in id order.
    pub fn present(&self, subject: Subject) -> Vec<DefectId> {
        let (base, ticket) = match subject {
            Subject::Commit(c) => (Some(c), None),
            Subject::Tree { base, ticket } => (base, Some(ticket)),
        };
        let mut out: Vec<DefectId> = match base {
            Some(c) => self.list.iter().filter(|d| d.on(c)).map(|d| d.id).collect(),
            None => Vec::new(),
        };
        if let Some(list) = ticket.and_then(|t| self.pending.get(&t)) {
            out.extend(list.iter().filter(|id| self.get(**id).fixed.is_none()));
        }
        out.sort();
        out
    }

    /// The defects of `subject` that `check` fails on.
    pub fn failing(&self, state: &State, subject: Subject, check: &str) -> Vec<DefectId> {
        self.present(subject)
            .into_iter()
            .filter(|&d| self.detects(state, d, check))
            .collect()
    }

    /// One run of `check` on `subject` at stage `found_in`: whether a defect makes it fail. The first
    /// detection of each defect is logged.
    pub fn run(
        &mut self,
        now: SimTime,
        found_in: Stage,
        subject: Subject,
        check: &str,
        state: &State,
        fx: &mut Effects,
    ) -> bool {
        let failing = self.failing(state, subject, check);
        for &id in &failing {
            let defect = &mut self.list[id.0 as usize];
            if defect.detected.is_none() && defect.fixed.is_none() {
                defect.detected = Some((now, found_in));
                fx.log(
                    now,
                    Logged::DefectDetected {
                        defect: id,
                        stage: found_in,
                    },
                );
            }
        }
        !failing.is_empty()
    }

    /// Whether one run of `check` fails spuriously, at its recorded rate.
    pub fn flake(&self, check: &str, rng: &mut Rng) -> bool {
        self.flake_rates
            .get(check)
            .is_some_and(|&rate| rng.chance(rate))
    }

    /// The recorded flake rate of `check` per run.
    pub fn flake_rate(&self, check: &str) -> f64 {
        self.flake_rates.get(check).copied().unwrap_or(0.0)
    }

    /// The verdict on `check` when a defect makes it fail (`broken`) or not: each run fails if
    /// broken or by flake, and `ignite_core::verdict` decides when to rerun and what the runs add
    /// up to.
    pub fn verdict(&self, check: &str, broken: bool, rng: &mut Rng) -> Outcome {
        let mut runs = Vec::new();
        loop {
            match verdict::next(&runs) {
                Next::Done(outcome) => return outcome,
                Next::Rerun => {
                    let fails = broken || self.flake(check, rng);
                    runs.push(if fails { Outcome::Fail } else { Outcome::Pass });
                }
                // Runs here never end incomplete, so this is not reached.
                Next::GiveUp => return Outcome::Incomplete,
            }
        }
    }

    /// Fixes `defect` now, for a fix loop that removed it before landing.
    pub fn fix(&mut self, now: SimTime, defect: DefectId, fx: &mut Effects) {
        self.fix_at(now, defect, None, fx);
    }

    /// Gives `copy`, a synthetic ticket, copies of `original`'s recorded defects with new ids
    /// and their own detector draws.
    pub fn copy_for(&mut self, original: TicketId, copy: TicketId) -> Vec<DefectId> {
        let sources = self.recorded.get(&original).cloned().unwrap_or_default();
        let mut ids = Vec::with_capacity(sources.len());
        for source in sources {
            let from = self.get(source).clone();
            let id = DefectId(self.list.len() as u32);
            let mut defect = Defect::new(id, Origin::Copy, from.kind, from.family);
            defect.landing = Some(copy);
            defect.copy_of = Some(source);
            defect.detectors = from
                .detectors
                .into_keys()
                .map(|c| (c, self.rng.next_f64()))
                .collect();
            self.list.push(defect);
            ids.push(id);
        }
        self.recorded.insert(copy, ids.clone());
        self.pending.insert(copy, ids.clone());
        ids
    }

    /// Counts of the defects built from the snapshot, by origin, kind and family.
    pub fn explain(&self) -> String {
        let built: Vec<&Defect> = self
            .list
            .iter()
            .filter(|d| d.origin != Origin::Copy)
            .collect();
        let mut origins: BTreeMap<&str, u32> = BTreeMap::new();
        let mut kinds: BTreeMap<&str, u32> = BTreeMap::new();
        let mut families: BTreeMap<&str, u32> = BTreeMap::new();
        for d in &built {
            *origins.entry(d.origin.name()).or_default() += 1;
            *kinds.entry(d.kind.name()).or_default() += 1;
            *families.entry(d.family.as_str()).or_default() += 1;
        }
        let line = |counts: &BTreeMap<&str, u32>| {
            let parts: Vec<String> = counts.iter().map(|(k, n)| format!("{k} {n}")).collect();
            if parts.is_empty() {
                "none".to_owned()
            } else {
                parts.join(", ")
            }
        };
        let mut out = String::new();
        let _ = writeln!(out, "defects from the snapshot: {}", built.len());
        let _ = writeln!(out, "  by origin: {}", line(&origins));
        let _ = writeln!(out, "  by kind: {}", line(&kinds));
        let _ = writeln!(out, "  by family: {}", line(&families));
        out
    }

    fn family<'a>(&'a self, state: &'a State, check: &str, fallback: &'a str) -> &'a str {
        state
            .checks
            .get(check)
            .map(|r| r.family.as_str())
            .or_else(|| self.families.get(check).map(String::as_str))
            .unwrap_or(fallback)
    }

    fn fix_at(&mut self, now: SimTime, id: DefectId, at: Option<CommitId>, fx: &mut Effects) {
        let defect = &mut self.list[id.0 as usize];
        if defect.fixed.is_some() {
            return;
        }
        defect.fixed = Some(now);
        defect.fixed_at = at;
        fx.log(now, Logged::DefectFixed { defect: id });
    }

    fn introduce(
        &mut self,
        now: SimTime,
        id: DefectId,
        index: usize,
        state: &mut State,
        fx: &mut Effects,
    ) {
        let commit = &mut state.staging[index];
        let defect = &mut self.list[id.0 as usize];
        if defect.fixed.is_some() || defect.commit.is_some() {
            return;
        }
        defect.introduced = Some(now);
        defect.commit = Some(commit.id);
        if !commit.defects.contains(&id) {
            commit.defects.push(id);
        }
        fx.log(
            now,
            Logged::DefectIntroduced {
                defect: id,
                commit: commit.id,
            },
        );
        self.introduced = true;
        if self.repaired_early.remove(&id) {
            let at = commit.id;
            self.fix_at(now, id, Some(at), fx);
        }
    }

    /// Handles the commits that reached `staging` since the last event.
    fn landings(&mut self, state: &mut State, fx: &mut Effects) {
        while self.seen_commits < state.staging.len() {
            let index = self.seen_commits;
            self.seen_commits += 1;
            let (id, landing, at) = {
                let c = &state.staging[index];
                (c.id, c.landing, c.at)
            };
            match landing {
                Landing::Ticket { ticket, .. } => {
                    let checks = self.repairs.get(&ticket);
                    let fixed: Vec<DefectId> = self
                        .list
                        .iter()
                        .filter(|d| d.commit.is_some() && d.fixed.is_none())
                        .filter(|d| {
                            d.fixed_by == Some(ticket)
                                || (d.detected.is_some()
                                    && checks.is_some_and(|cs| {
                                        cs.iter().any(|c| d.detectors.contains_key(c))
                                    }))
                        })
                        .map(|d| d.id)
                        .collect();
                    for d in fixed {
                        self.fix_at(at, d, Some(id), fx);
                    }
                    let early = self.list.iter().filter(|d| {
                        d.fixed_by == Some(ticket)
                            && d.landing != Some(ticket)
                            && d.commit.is_none()
                            && d.fixed.is_none()
                    });
                    self.repaired_early.extend(early.map(|d| d.id));
                    state.close_regressions(|r| r.ticket == ticket);
                    for d in self.pending.remove(&ticket).unwrap_or_default() {
                        self.introduce(at, d, index, state, fx);
                    }
                }
                Landing::Revert { culprit } => {
                    let fixed: Vec<DefectId> = self
                        .list
                        .iter()
                        .filter(|d| {
                            d.commit == Some(culprit) && d.landing.is_some() && d.fixed.is_none()
                        })
                        .map(|d| d.id)
                        .collect();
                    for d in fixed {
                        self.fix_at(at, d, Some(id), fx);
                    }
                }
            }
        }
    }

    /// Introduces outside defects whose time has come at the tip of `staging`.
    fn outside_causes(&mut self, now: SimTime, state: &mut State, fx: &mut Effects) {
        if state.staging.is_empty() {
            return;
        }
        let index = state.staging.len() - 1;
        let due = self
            .outside
            .iter()
            .take_while(|id| self.get(**id).appears.is_none_or(|t| t <= now))
            .count();
        for id in self.outside.drain(..due).collect::<Vec<_>>() {
            self.introduce(now, id, index, state, fx);
        }
    }

    /// Marks product defects that `master` now reaches as escaped.
    fn escapes(&mut self, now: SimTime, state: &State) {
        if state.master == self.master && !self.introduced {
            return;
        }
        self.master = state.master;
        self.introduced = false;
        let Some(master) = state.master else {
            return;
        };
        for defect in &mut self.list {
            if defect.kind == Kind::Product && defect.escaped.is_none() && defect.on(master) {
                defect.escaped = Some(now);
            }
        }
    }
}

/// Whether `check` of `family` runs at all under the scenario and its record: not deleted, not
/// in a family whose stage is `off`, and not switched off. Used by the simulator's gate and tip
/// parts to leave such checks out of a plan.
pub fn runs(state: &State, check: &str, family: &str) -> bool {
    let deleted = state
        .scenario
        .checks
        .delete
        .iter()
        .any(|pattern| glob(pattern, check) || glob(pattern, family));
    let off_stage = matches!(
        state.scenario.stage.get(family),
        Some(StageRule::At(StagePlace::Off))
    );
    let off_record = state.checks.get(check).is_some_and(|r| !r.on);
    !(deleted || off_stage || off_record)
}

/// Whether `text` matches `pattern`, in which `*` matches any run of characters. Public for
/// the simulator's `ablate --checks`, which deletes the checks a glob matches.
pub fn glob(pattern: &str, text: &str) -> bool {
    let Some((head, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut text) = text.strip_prefix(head) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let tail = parts.pop().unwrap_or("");
    for part in parts {
        match text.find(part) {
            Some(i) => text = &text[i + part.len()..],
            None => return false,
        }
    }
    text.len() >= tail.len() && text.ends_with(tail)
}

impl Part for Defects {
    fn handle(&mut self, now: SimTime, _ev: &Event, state: &mut State, fx: &mut Effects) {
        for regression in &state.regressions {
            self.repairs
                .entry(regression.ticket)
                .or_default()
                .insert(regression.check.clone());
        }
        self.landings(state, fx);
        self.outside_causes(now, state, fx);
        self.escapes(now, state);
    }
}

#[cfg(test)]
mod tests {
    use super::glob;

    #[test]
    fn globs_match_stars_anywhere() {
        assert!(glob("alpha", "alpha"));
        assert!(!glob("alpha", "alphabet"));
        assert!(glob("alpha-*", "alpha-unit"));
        assert!(glob("*-unit", "alpha-unit"));
        assert!(glob("a*p*t", "alpha-unit"));
        assert!(!glob("a*z*t", "alpha-unit"));
        assert!(glob("*", ""));
        assert!(!glob("ab*ba", "aba"));
    }
}
