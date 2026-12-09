//! Selects effect voices before they reach the mixer and lets the audio thread stop one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use kit_frame::frame::SoundId;
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// The most effects that can play together. Music has its own player.
pub(super) const LIMIT: usize = 16;

/// Effect priorities in ascending order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Ambient,
    Theirs,
    Own,
}

/// A cue that has passed its per-cue copy limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    pub cue: SoundId,
    pub priority: Priority,
}

/// A voice known to the audio thread, including when it was sent to the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playing {
    pub id: u64,
    pub priority: Priority,
    pub started: Instant,
}

/// Which asks to send to the mixer and which playing voices to end.
#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub start: Vec<Ask>,
    pub stop: Vec<u64>,
}

/// From oldest to newest, including asks that have yet to reach the mixer.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Age {
    Playing { started: Instant, id: u64 },
    Asked(usize),
}

/// Keeps the sixteen highest-priority voices, preferring newer voices at equal priority.
/// Starts stay in request order and stops run from lowest priority and oldest to newest.
#[must_use]
pub fn choose(asked: &[Ask], playing: &[Playing]) -> Choice {
    if asked.len() + playing.len() <= LIMIT {
        return Choice {
            start: asked.to_vec(),
            stop: Vec::new(),
        };
    }

    let mut ranked: Vec<_> = playing
        .iter()
        .map(|voice| {
            (
                voice.priority,
                Age::Playing {
                    started: voice.started,
                    id: voice.id,
                },
            )
        })
        .chain(
            asked
                .iter()
                .enumerate()
                .map(|(index, ask)| (ask.priority, Age::Asked(index))),
        )
        .collect();
    ranked.sort_unstable();
    let (dropped, kept) = ranked.split_at(ranked.len() - LIMIT);
    let stop = dropped
        .iter()
        .filter_map(|&(_, age)| match age {
            Age::Playing { id, .. } => Some(id),
            Age::Asked(_) => None,
        })
        .collect();
    let mut starts: Vec<_> = kept
        .iter()
        .filter_map(|&(_, age)| match age {
            Age::Asked(index) => Some(index),
            Age::Playing { .. } => None,
        })
        .collect();
    starts.sort_unstable();
    Choice {
        start: starts.into_iter().map(|index| asked[index]).collect(),
        stop,
    }
}

/// Wraps a converted effect so a stop is checked before every output sample.
pub(super) struct Done<I> {
    input: I,
    finished: Arc<AtomicBool>,
}

impl<I> Done<I> {
    pub(super) fn new(input: I, finished: Arc<AtomicBool>) -> Self {
        Self { input, finished }
    }
}

impl<I> Drop for Done<I> {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

impl<I: Source> Iterator for Done<I> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.finished.load(Ordering::Relaxed) {
            return None;
        }
        self.input.next()
    }
}

impl<I: Source> Source for Done<I> {
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.input.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.input.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.input.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;

    use rodio::buffer::SamplesBuffer;
    use rodio::source::UniformSourceIterator;

    use super::*;

    #[test]
    fn a_stopped_effect_leaves_the_mixer_on_its_next_sample() {
        let mono = NonZero::new(1).unwrap();
        let stereo = NonZero::new(2).unwrap();
        let input_rate = NonZero::new(24_000).unwrap();
        let output_rate = NonZero::new(48_000).unwrap();
        let (mixer, mut output) = rodio::mixer::mixer(stereo, output_rate);
        let effect = SamplesBuffer::new(mono, input_rate, vec![1.0; 4]);
        let effect = UniformSourceIterator::new(effect, stereo, output_rate);
        let stopped = Arc::new(AtomicBool::new(false));
        mixer.add(Done::new(effect, Arc::clone(&stopped)));

        let other = SamplesBuffer::new(stereo, output_rate, vec![0.5; 2]);
        let finished = Arc::new(AtomicBool::new(false));
        mixer.add(Done::new(other, Arc::clone(&finished)));

        assert_eq!(output.next(), Some(1.5));
        stopped.store(true, Ordering::Relaxed);
        assert_eq!(output.next(), Some(0.5));
        assert!(!finished.load(Ordering::Relaxed));
        assert_eq!(output.next(), None);
        assert!(finished.load(Ordering::Relaxed));
    }
}
