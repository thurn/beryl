//! The sampling clock for interface audits of recorded scripts.

use std::collections::BTreeSet;

use game_play::play::record::ScriptRecord;

/// Every clock tick, including the recording's end even when it falls between ticks.
#[must_use]
pub fn every_tick(tick: u64, end: u64) -> Vec<u64> {
    let mut ticks: Vec<u64> = (0..=end / tick).map(|number| number * tick).collect();
    ticks.push(end);
    ticks.dedup();
    ticks
}

/// The check times of a recording whose inputs were given at `given_at` and whose scripts are
/// `history`, up to `end`, in order, each once.
#[must_use]
pub fn times(
    given_at: &[u64],
    history: &[ScriptRecord],
    own_times: &[u64],
    (end, transparent): (u64, f32),
) -> Vec<u64> {
    let mut times: BTreeSet<u64> = given_at.iter().copied().collect();
    // What the prompts draw themselves changes outside every script.
    times.extend(own_times);
    for script in history {
        let Some(start) = script.start else {
            continue;
        };
        let real = |t: u64| script.real(t).unwrap_or(start);
        times.insert(start);
        times.insert(real(script.end));
        for record in &script.segments {
            let segment = record.segment;
            times.insert(real(segment.start));
            times.insert(real(segment.end()));
            for moment in segment.moments() {
                times.insert(real(moment));
            }
        }
        for step in &script.steps {
            times.insert(real(step.from));
            times.insert(real(step.to));
        }
        for run in &script.effects {
            times.insert(real(run.start));
            times.insert(real(run.start + run.duration / 2));
            times.insert(real(run.start + last_seen(run.duration, transparent)));
            times.insert(real(run.start + run.duration));
        }
    }
    times.into_iter().filter(|&t| t <= end).collect()
}

/// How far into an effect run of `duration` an element it fades out, such as the amount a
/// life total changed by (`hud::counts`), is last seen: its opacity falls from 1 to 0 over the
/// run, and the checks stop seeing it at `audit.transparent`. The element has moved farthest
/// from where it began by then, so a line of text it crosses only late in the run, as the
/// change crosses the "Combat" notice under the total, is crossed here, which neither the
/// run's start nor its middle shows.
fn last_seen(duration: u64, transparent: f32) -> u64 {
    // A little short of the threshold, so that rounding never leaves the element transparent.
    let through = f64::from(1.0 - transparent) * 0.95;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "an effect lasts seconds at most, and the fraction is between 0 and 1"
    )]
    let at = (duration as f64 * through) as u64;
    at
}

/// Every clock tick in the half-open sampling windows, including the recording's end
/// when it falls between ticks.
#[must_use]
pub fn sampled(
    windows: impl IntoIterator<Item = (u64, u64)>,
    tick: u64,
    end: u64,
) -> BTreeSet<u64> {
    let mut times = BTreeSet::new();
    for (from, until) in windows {
        let mut t = from.div_ceil(tick) * tick;
        while t < until && t <= end {
            times.insert(t);
            t += tick;
        }
        if from <= end && end < until {
            times.insert(end);
        }
    }
    times
}
