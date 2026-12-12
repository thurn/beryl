//! Narrowing a failing check's candidate landings to one by running the check at earlier
//! commits (see "Finding the culprit" in `docs/ignite.md`).
//!
//! When no landing in the range changed the check's inputs, every landing is a candidate. A
//! search whose runs all fail then narrows to the oldest landing, and that blame rests only on
//! the check having passed at `good`. On 2026-12-09 that assumption was wrong: three engine
//! checks already failed at `good`, and the search blamed a landing that changed two of
//! Ignite's own test files. So before blaming the oldest landing of such a range, the search
//! runs the check once at `good` ([`confirm_good`]).
//!
//! A bisection's blame rests the same way on the run that passed at the commit just before the
//! culprit, and a probe may reuse a result cached for an input hash that an older commit shared.
//! On 2026-12-11 such a pass bounded three searches, which named a landing that broke none of
//! the checks: one of them failed on two machines at that very commit. So a search that narrows
//! to one landing by running the check also runs it at the commit before that landing, ignoring
//! cached results, and names no culprit when that run fails.

use ignite_core::ids::Commit;
use ignite_core::protocol::Outcome;
use ignite_core::tipround::CulpritSearch;

use super::{Culprit, MAX_RUNS, TipLanding, touches};

/// Whether a probe must run the check again, ignoring any result cached for its input hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fresh {
    /// A cached result for the same inputs answers the probe.
    Cached,
    /// The check runs on this machine whatever the cache holds.
    Uncached,
}

/// The first bad commit a previous check in the same round narrowed to. Checks that fail
/// together often share one culprit, so probing that boundary first avoids repeating a full
/// search on commits the tip tree just built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CulpritHint {
    pub first_bad: Commit,
}

/// Narrows the landings between a pass at `good` and a known failure at the end of
/// `landings` by running one check at candidate commits.
pub(crate) fn bisect(
    landings: &[TipLanding],
    inputs: &[String],
    good: &Commit,
    probe: impl FnMut(&Commit, Fresh) -> Option<Outcome>,
) -> Option<Culprit> {
    bisect_with_hint(landings, inputs, good, None, probe)
}

struct SearchBounds<'a> {
    landings: &'a [TipLanding],
    candidates: &'a [usize],
    low: usize,
    high: usize,
    runs: u32,
    stopped: Option<String>,
}

impl<'a> SearchBounds<'a> {
    fn new(landings: &'a [TipLanding], candidates: &'a [usize]) -> Self {
        Self {
            landings,
            candidates,
            low: 0,
            high: candidates.len(),
            runs: 0,
            stopped: None,
        }
    }

    fn after(&self, pos: usize) -> Option<Commit> {
        self.landings[self.candidates[pos - 1]].last().cloned()
    }

    fn probe_at(
        &mut self,
        pos: usize,
        probe: &mut impl FnMut(&Commit, Fresh) -> Option<Outcome>,
    ) -> Option<Outcome> {
        let Some(at) = self.after(pos) else {
            self.stopped = Some("a landing in the range has no commits".to_owned());
            return None;
        };
        let outcome = probe(&at, Fresh::Cached);
        self.runs += 1;
        match outcome {
            Some(Outcome::Pass | Outcome::Flaky) => self.low = pos,
            Some(Outcome::Fail) => self.high = pos,
            // A run that says nothing cannot narrow the range.
            Some(Outcome::Incomplete) => {
                self.stopped = Some(format!("the run at {at} was incomplete"));
            }
            None => {
                self.stopped = Some(format!("the run at {at} did not report the check"));
            }
        }
        outcome
    }

    fn try_hint(
        &mut self,
        hint: &CulpritHint,
        probe: &mut impl FnMut(&Commit, Fresh) -> Option<Outcome>,
    ) {
        let Some(idx) = self
            .candidates
            .iter()
            .position(|&c| self.landings[c].last() == Some(&hint.first_bad))
        else {
            return;
        };
        let (good_pos, bad_pos) = (idx, idx + 1);
        if good_pos > self.low && good_pos < self.high && self.runs < MAX_RUNS {
            self.probe_at(good_pos, probe);
        }
        if self.stopped.is_none()
            && self.high - self.low > 1
            && self.low == good_pos
            && bad_pos > self.low
            && bad_pos < self.high
            && self.runs < MAX_RUNS
        {
            self.probe_at(bad_pos, probe);
        }
    }
}

/// Like [`bisect`], but checks `hint`'s boundary first when present and gallops backwards from
/// the newest landing on wide ranges (more than four candidates) so recent culprits are found
/// in one to three probes instead of jumping dozens of landings into the past.
pub(super) fn bisect_with_hint(
    landings: &[TipLanding],
    inputs: &[String],
    good: &Commit,
    hint: Option<&CulpritHint>,
    mut probe: impl FnMut(&Commit, Fresh) -> Option<Outcome>,
) -> Option<Culprit> {
    if landings.is_empty() {
        return None;
    }
    let touching: Vec<usize> = (0..landings.len())
        .filter(|&i| touches(&landings[i].paths, inputs))
        .collect();
    // A failure that no landing explains (a changed toolchain, say) blames every landing.
    let unexplained = touching.is_empty();
    let candidates: Vec<usize> = if unexplained {
        (0..landings.len()).collect()
    } else {
        touching
    };
    let mut bounds = SearchBounds::new(landings, &candidates);
    if bounds.high - bounds.low > 1
        && let Some(hint) = hint
    {
        bounds.try_hint(hint, &mut probe);
    }
    // On wide ranges (such as a platform gap), gallop backwards from the newest candidate by
    // powers of two until a passing commit brackets the culprit, then binary search inside it.
    let mut gallop = (bounds.low == 0 && bounds.high > 4).then_some(1usize);
    while bounds.stopped.is_none() && bounds.high - bounds.low > 1 {
        if bounds.runs >= MAX_RUNS {
            bounds.stopped = Some(format!("it reached its limit of {MAX_RUNS} runs"));
            break;
        }
        let pos = if let Some(step) = gallop {
            let candidate = bounds.high.saturating_sub(step);
            if candidate > bounds.low {
                candidate
            } else {
                gallop = None;
                usize::midpoint(bounds.low, bounds.high)
            }
        } else {
            usize::midpoint(bounds.low, bounds.high)
        };
        match bounds.probe_at(pos, &mut probe) {
            Some(Outcome::Pass | Outcome::Flaky) => gallop = None,
            Some(Outcome::Fail) => {
                if let Some(step) = &mut gallop {
                    *step = step.saturating_mul(2);
                }
            }
            _ => break,
        }
    }
    let first_suspect = candidates[bounds.low];
    let last_good = match first_suspect.checked_sub(1) {
        Some(previous) => landings[previous].last().cloned(),
        None => Some(good.clone()),
    };
    let mut unconfirmed = None;
    let narrowed = bounds.stopped.is_none() && bounds.high - bounds.low == 1;
    if narrowed
        && (bounds.runs > 0 || unexplained)
        && let Some(before) = &last_good
    {
        match confirm_good(&mut bounds, before, &mut probe) {
            GoodRun::Passed => {}
            GoodRun::Failed if before == good => return older_than_range(&bounds, good),
            GoodRun::Failed => return Some(fails_before_culprit(&bounds, good, before)),
            GoodRun::Unknown(why) => unconfirmed = Some(why),
        }
    }
    let (low, high, runs) = (bounds.low, bounds.high, bounds.runs);
    let search = match bounds.stopped.take() {
        Some(why) => CulpritSearch::EndedEarly {
            runs,
            candidates: u32::try_from(high - low).unwrap_or(u32::MAX),
            why,
        },
        None if candidates.len() == 1 && runs == 0 => CulpritSearch::OneCandidate,
        None => CulpritSearch::Bisected { runs },
    };
    let (Some(first_bad), Some(last_good)) = (bounds.after(high), last_good) else {
        return None;
    };
    let suspects = candidates[low..high]
        .iter()
        .map(|&i| landings[i].clone())
        .collect();
    Some(Culprit {
        suspects,
        first_bad,
        last_good,
        runs,
        search,
        unconfirmed,
    })
}

/// What the run at `good` said, before the search blames the oldest landing.
enum GoodRun {
    Passed,
    Failed,
    /// The run was not made, was incomplete or did not report the check, for the reason given.
    Unknown(String),
}

/// Runs the check once at `good`, the commit before the landing the search would blame,
/// ignoring cached results. The run counts against [`MAX_RUNS`], so a search that used every
/// run leaves `good` unconfirmed.
fn confirm_good(
    bounds: &mut SearchBounds<'_>,
    good: &Commit,
    probe: &mut impl FnMut(&Commit, Fresh) -> Option<Outcome>,
) -> GoodRun {
    if bounds.runs >= MAX_RUNS {
        return GoodRun::Unknown(format!("the search had used its limit of {MAX_RUNS} runs"));
    }
    bounds.runs += 1;
    match probe(good, Fresh::Uncached) {
        Some(Outcome::Pass | Outcome::Flaky) => GoodRun::Passed,
        Some(Outcome::Fail) => GoodRun::Failed,
        Some(Outcome::Incomplete) => GoodRun::Unknown(format!("the run at {good} was incomplete")),
        None => GoodRun::Unknown(format!("the run at {good} did not report the check")),
    }
}

/// The result of a search whose check also failed at `good`: no landing in the range caused the
/// failure, so it names no suspect, and the regression is filed without a culprit.
fn older_than_range(bounds: &SearchBounds<'_>, good: &Commit) -> Option<Culprit> {
    let first_bad = bounds.after(bounds.high)?;
    Some(Culprit {
        suspects: Vec::new(),
        first_bad,
        last_good: good.clone(),
        runs: bounds.runs,
        search: CulpritSearch::EndedEarly {
            runs: bounds.runs,
            candidates: 0,
            why: format!(
                "the check also fails at the last good commit {good}, so the cause is older \
                 than this range or lies outside the repository"
            ),
        },
        unconfirmed: None,
    })
}

/// The result of a search whose check also failed, in an uncached run, at `before`, the commit
/// just before the landing it narrowed to. A cached pass there misled the search, so it names
/// no landing. The range runs from `good` to `before`, and the landings in it, all of which the
/// search had cleared on passes that may have been cached, stay candidates.
fn fails_before_culprit(bounds: &SearchBounds<'_>, good: &Commit, before: &Commit) -> Culprit {
    Culprit {
        suspects: Vec::new(),
        first_bad: before.clone(),
        last_good: good.clone(),
        runs: bounds.runs,
        search: CulpritSearch::EndedEarly {
            runs: bounds.runs,
            candidates: u32::try_from(bounds.low).unwrap_or(u32::MAX),
            why: format!(
                "the check fails at {before}, the commit before the named culprit, in a run \
                 that ignored cached results"
            ),
        },
        unconfirmed: None,
    }
}
