//! [`Asking`]: the answers a run that may pause is given, carried in the sink so a question
//! can be asked from any depth of the rules (architecture §7.3).
//!
//! A resolution's body asks its questions through the resolution it runs in. A replacement
//! effect's choice (see [CR 616.1]) can come up below code that has no resolution to ask
//! through: the draw of the draw step, or a draw in the middle of a body that never declared
//! it asks. The record of answers, and the question a run stopped at, live here instead,
//! beside the events, which go everywhere the rules do.
//!
//! A run that may pause is run on a copy of the state with the record so far. A question
//! the record cannot answer is kept here and the run stops: the code that asked returns
//! [`Full`](crate::fixed::Full::here()), which every function of the rules already passes up, and
//! whoever opened the run tells the two apart with [`Asking::paused`]. The copy is then
//! discarded and the question waits in the committed state's `pending` with the record.
//!
//! A run also replays the random outcomes its earlier runs produced before their questions:
//! a card picked at random or a coin flip ([`crate::chance`]) is recorded in the record, in
//! the order it came among the answers, and a later run reads it back instead of the game's
//! randomness. A state determinized for search draws from other random streams, so a run
//! there would otherwise pick another card than the run that asked the question did, and
//! the recorded answers would answer another card's questions.
//!
//! [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
//!
//! Implements: none. Records answers and the question that paused a run.

use crate::decision::{Choice, Decision};
use crate::fixed::Full;
use crate::layout::{Layout, Queue, Small};

/// The answers of the run under way, how many it has used, and the question it stopped at.
#[derive(Debug, Default)]
pub struct Asking<L: Layout = Small> {
    record: L::Queue<L::Index, 32>,
    used: usize,
    /// The record's entries, by position, that hold a random outcome rather than an answer
    /// (bit `i` for entry `i`; [`crate::state::Resolving`], "Random outcomes").
    random: u32,
    /// The record and random entries of the run that ended last, for [`Asking::take_record`].
    ended: (L::Queue<L::Index, 32>, u32),
    /// Whether a question the record cannot answer stops the run: the run is on a copy of the
    /// state, which the caller discards. Outside such a run a question takes its first
    /// candidate.
    open: bool,
    question: Option<Decision<L>>,
    /// Whether the question the run stopped at is a hidden pick, whose answer is recorded as
    /// the slot picked ([`crate::state::Resolving`], "Hidden picks"). It outlives
    /// [`Asking::end`], for the caller to read with [`Asking::take_hidden`].
    hidden: bool,
    /// Whether an entry copy replacement paused the run. Scenario traces read this
    /// after [`Asking::end`] to tell this choice apart from other optional picks.
    /// [`Asking::begin`] clears it, so a mark left by an earlier run that nothing took
    /// cannot label a later question, such as the copy's own enters trigger, as a copy
    /// choice.
    enter_as_copy: bool,
}

impl<L: Layout> Asking<L> {
    /// Starts a run that answers from `record`, then stops at the first question it cannot
    /// answer if `open`.
    #[inline]
    pub fn begin(&mut self, record: &[L::Index], open: bool) -> Result<(), Full> {
        self.begin_replaying(record, 0, open)
    }

    /// [`Asking::begin`] with the entries of `record` that `random` marks (bit `i` for entry
    /// `i`) read as the random outcomes of earlier runs ([`Asking::random_outcome`]).
    #[inline]
    pub fn begin_replaying(
        &mut self,
        record: &[L::Index],
        random: u32,
        open: bool,
    ) -> Result<(), Full> {
        self.record.clear();
        for &answer in record {
            self.record.push(answer)?;
        }
        self.random = random;
        self.ended.0.clear();
        self.ended.1 = 0;
        self.used = 0;
        self.open = open;
        self.question = None;
        self.hidden = false;
        self.enter_as_copy = false;
        Ok(())
    }

    /// Ends the run. Returns the question it stopped at, if it did. The record, with the
    /// random outcomes the run added to it, is kept for [`Asking::take_record`] until the
    /// next run begins.
    #[inline]
    pub fn end(&mut self) -> Option<Decision<L>> {
        core::mem::swap(&mut self.ended.0, &mut self.record);
        self.ended.1 = core::mem::take(&mut self.random);
        self.record.clear();
        self.used = 0;
        self.open = false;
        self.question.take()
    }

    /// The record the last run ended with, and the entries of it that hold random outcomes:
    /// the record it began with, and each random outcome it produced past that record before
    /// its question. A paused resolution keeps both for its next run.
    #[inline]
    pub fn take_record(&mut self) -> (L::Queue<L::Index, 32>, u32) {
        core::mem::take(&mut self.ended)
    }

    /// The outcome an earlier run of the body recorded for the random event the run has come
    /// to, if the record's next entry holds one.
    #[inline]
    pub fn random_outcome(&mut self) -> Option<L::Index> {
        let marked = u32::try_from(self.used)
            .ok()
            .and_then(|i| self.random.checked_shr(i))
            .is_some_and(|bits| bits & 1 != 0);
        if !marked {
            return None;
        }
        let &outcome = self.record.as_slice().get(self.used)?;
        self.used += 1;
        Some(outcome)
    }

    /// Records `outcome`, the result of a random event the record holds none for, so that a
    /// later run of a body that pauses replays it. Only an open run that has used its whole
    /// record adds to it: a run that cannot pause is never run again, and a random event met
    /// before the record's end is one the earlier runs did not meet. A record too long for
    /// `random` to mark is refused as a full record is.
    #[inline]
    pub fn note_random(&mut self, outcome: L::Index) -> Result<(), Full> {
        if !self.open || self.used != self.record.len() {
            return Ok(());
        }
        let position = u32::try_from(self.used).map_err(|_| Full::here())?;
        self.random |= 1u32.checked_shl(position).ok_or(Full::here())?;
        self.record.push(outcome)?;
        self.used += 1;
        Ok(())
    }

    /// The next recorded answer, if the record has one left.
    #[inline]
    pub fn recorded(&mut self) -> Option<Choice> {
        let &answer = self.record.as_slice().get(self.used)?;
        self.used += 1;
        Some(Choice(answer.into()))
    }

    /// Reads one range answer. Its maximum selects the encoding, so a paused run
    /// reads the same record after the state widens.
    pub fn recorded_number(&mut self, max: L::Count) -> Option<Choice> {
        if max <= L::Count::from(u8::MAX) {
            return self
                .recorded()
                .map(|choice| Choice::Number(u64::from(choice.index())));
        }
        let words = self.record.as_slice().get(self.used..self.used + 4)?;
        self.used += 4;
        let number = words.iter().rev().fold(0, |high, &word| {
            (high << 16) | u64::from(Into::<u16>::into(word))
        });
        Some(Choice::Number(number))
    }

    /// Whether a question with no recorded answer stops the run.
    #[inline]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Stops the run at `question`. The caller returns [`Full`] to unwind.
    #[inline]
    #[track_caller]
    pub fn stop(&mut self, question: Decision<L>) -> Full {
        debug_assert!(self.open, "a run stopped that cannot pause");
        self.question = Some(question);
        Full::here()
    }

    /// Notes that the question the run is stopping at is a hidden pick.
    #[inline]
    pub fn stop_hidden(&mut self) {
        self.hidden = true;
    }

    /// Whether the question the last run stopped at is a hidden pick, forgetting it.
    #[inline]
    pub fn take_hidden(&mut self) -> bool {
        core::mem::take(&mut self.hidden)
    }

    /// Marks the stop at a copy choice made as a permanent enters the battlefield.
    pub fn mark_enter_as_copy(&mut self) {
        debug_assert!(self.paused());
        self.enter_as_copy = true;
    }

    /// Takes the marker for the stop just reached. The trace takes it at each decision.
    pub fn take_enter_as_copy(&mut self) -> bool {
        core::mem::take(&mut self.enter_as_copy)
    }

    /// Whether the run stopped at a question, so that the [`Full`] it returned is that stop
    /// and not a capacity running out.
    #[inline]
    pub fn paused(&self) -> bool {
        self.question.is_some()
    }
}
