//! When each family of a tip round was waiting for cores, listing, building and running checks.
//!
//! [`super::TipRound`]'s sums add up families that run at once, so they cannot show a round over
//! time. A round therefore also sends each family's phases as intervals from the round's start,
//! which the dashboard draws as one row per family. Close intervals of one family and phase are
//! merged, and each family keeps at most [`SPANS_PER_FAMILY`], so a round's record stays small
//! however many batches it ran.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The most spans one family keeps in a round. Past that, the family's last span is extended
/// to cover the rest.
pub const SPANS_PER_FAMILY: usize = 64;

/// Intervals of one family and phase closer than this, in seconds, are merged into one.
pub const MERGE_GAP_S: f64 = 1.0;

/// What a family was doing during a [`FamilySpan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpanPhase {
    /// A command of the family waited for cores before it started.
    Waiting,
    /// The family's `list` command ran.
    Listing,
    /// A build product the family needs was being made current, waiting for it included.
    Building,
    /// The family's checks ran before `master` moved to the tip.
    ChecksBefore,
    /// The family's checks ran after `master` moved, past the tip budget.
    ChecksAfter,
}

impl SpanPhase {
    /// The phase as stored and serialised, such as `checksbefore`.
    pub fn as_str(self) -> &'static str {
        match self {
            SpanPhase::Waiting => "waiting",
            SpanPhase::Listing => "listing",
            SpanPhase::Building => "building",
            SpanPhase::ChecksBefore => "checksbefore",
            SpanPhase::ChecksAfter => "checksafter",
        }
    }

    /// The phase [`SpanPhase::as_str`] names, or `None`.
    pub fn parse(text: &str) -> Option<SpanPhase> {
        [
            SpanPhase::Waiting,
            SpanPhase::Listing,
            SpanPhase::Building,
            SpanPhase::ChecksBefore,
            SpanPhase::ChecksAfter,
        ]
        .into_iter()
        .find(|phase| phase.as_str() == text)
    }
}

/// One interval during which `family` was in `phase`, in seconds from the round's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FamilySpan {
    pub family: String,
    pub phase: SpanPhase,
    pub start_s: f64,
    pub end_s: f64,
}

/// `spans` with each family's intervals of one phase merged where they overlap or the gap
/// between them is under [`MERGE_GAP_S`], and each family cut to [`SPANS_PER_FAMILY`] spans by
/// extending its last kept span over the rest. Sorted by family, then start. Intervals that end
/// before they start, or whose times are not finite, are dropped.
pub fn merge_spans(mut spans: Vec<FamilySpan>) -> Vec<FamilySpan> {
    spans.retain(|span| span.start_s.is_finite() && span.end_s >= span.start_s);
    spans.sort_by(|a, b| {
        a.family
            .cmp(&b.family)
            .then(a.start_s.total_cmp(&b.start_s))
            .then(a.phase.cmp(&b.phase))
    });
    let mut merged: Vec<FamilySpan> = Vec::with_capacity(spans.len());
    // For the family being merged: where it starts in `merged`, and the index of its last span
    // of each phase.
    let mut first = 0;
    let mut last_of: BTreeMap<SpanPhase, usize> = BTreeMap::new();
    for span in spans {
        if merged
            .get(first)
            .is_some_and(|kept| kept.family != span.family)
        {
            first = merged.len();
            last_of.clear();
        }
        if let Some(&at) = last_of.get(&span.phase)
            && span.start_s - merged[at].end_s < MERGE_GAP_S
        {
            merged[at].end_s = merged[at].end_s.max(span.end_s);
        } else if merged.len() - first < SPANS_PER_FAMILY {
            last_of.insert(span.phase, merged.len());
            merged.push(span);
        } else if let Some(last) = merged.last_mut() {
            last.end_s = last.end_s.max(span.end_s);
        }
    }
    merged
}
