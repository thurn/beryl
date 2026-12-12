//! A paused resolution's record of answers and random outcomes (architecture §7.3).
//!
//! Implements: none. Stores the answers a paused resolution was given and what chance produced in it.

use crate::bitboard::Bitboard;
use crate::decision::Decision;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue, Small};

/// A paused resolution (architecture §7.3), or a step's paused turn-based actions
/// ([`Pending::StepActions`]): the answers it has been given so far, and the question it
/// stopped at. The committed state is still the state before the resolution or the actions
/// began, except that it keeps known what the runs showed.
///
/// # Hidden picks
///
/// A pick a player makes without revealing it ([`vellum_card::Effect::Choose`] with `hidden`;
/// see [CR 101.4a]) is recorded as the slot picked ([`hidden_pick_answer`]), not as an index into
/// its candidates: which of a hand's cards a filter accepts is hidden from the other players,
/// so a state determinized for one of them may give the question other candidates, and an
/// index would name another card. `hidden` marks the record's entries that hold such a slot,
/// and determinization deals each slot picked a card the pick's filter accepts
/// ([`crate::observation::Observation::determinize`]).
///
/// # Random outcomes
///
/// A card picked at random or a coin flip that a run met before its question is recorded too,
/// among the answers in the order it came: a picked card as the slot picked
/// ([`hidden_pick_answer`]), and a flip as 1 if it was won and 0 if not. `random` marks those
/// entries. Every later run reads them back instead of drawing again ([`crate::asking`]), so it
/// meets the same cards and asks the same questions. A state determinized for search draws
/// from random streams dealt anew ([`crate::observation::Observation::determinize`]), and would
/// otherwise pick another card than the one the recorded answers are about.
///
/// [CR 101.4a]: https://yawgatog.com/resources/magic-rules/#R1014a
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolving<L: Layout = Small> {
    pub record: L::Queue<L::Index, 32>,
    pub question: Decision<L>,
    /// What each player knew as the resolution began. Every run of the body starts from it,
    /// not from what earlier runs showed, so a run asks its questions with the candidates the
    /// first run asked them with and each recorded index names the answer it named then.
    /// The kernel's own: [`State::pause_resolution`] keeps it and
    /// [`State::resume_resolution`] gives it back, so nothing else decides what a player
    /// knows.
    pub(crate) knowledge: L::PerPlayer<Bitboard<L::Slot>>,
    /// The record's entries, by position, that answer a hidden pick (bit `i` for entry `i`).
    pub(crate) hidden: u32,
    /// The record's entries, by position, that hold a random outcome rather than an answer
    /// (bit `i` for entry `i`; "Random outcomes").
    pub random: u32,
    /// Whether the question is a hidden pick, whose answer [`State::record_answer`] marks as
    /// one.
    pub(crate) asks_hidden: bool,
    /// The seat that confirmed lone mana plans when this resolution began. Replaying the
    /// body to a question must consume the same answers after the player changes stops.
    pub asks_payment: Option<Seat>,
}

impl Copy for Resolving<Small> {}

/// Every field, but the hidden picks and random outcomes only where there are any: a
/// resolution with none hashes as it did before they were recorded, so the states the
/// benchmark corpora pin by their hashes still hash the same.
impl<L: Layout> std::hash::Hash for Resolving<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        let Resolving {
            record,
            question,
            knowledge,
            hidden,
            random,
            asks_hidden,
            asks_payment,
        } = self;
        (record, question, knowledge).hash(h);
        if *hidden != 0 || *asks_hidden {
            (hidden, asks_hidden).hash(h);
        }
        if *random != 0 {
            random.hash(h);
        }
        if let Some(seat) = asks_payment {
            seat.hash(h);
        }
    }
}

impl<L: Layout> Resolving<L> {
    /// Whether the question is a hidden pick, answered with the slot picked.
    #[inline]
    pub fn asks_hidden(&self) -> bool {
        self.asks_hidden
    }

    /// The slots the hidden picks recorded so far picked, in the order picked; a pick of
    /// nothing names none.
    pub fn hidden_picks(&self) -> impl Iterator<Item = L::Slot> + '_ {
        self.recorded_answers()
            .filter(|&(_, hidden)| hidden)
            .filter_map(|(answer, _)| hidden_pick_of::<L>(answer))
    }

    /// The recorded answers to questions, in the order given, without the random outcomes
    /// recorded among them.
    pub fn answers(&self) -> impl Iterator<Item = L::Index> + '_ {
        let random = self.random;
        self.record
            .iter()
            .enumerate()
            .filter_map(move |(i, &answer)| {
                let marked = u32::try_from(i)
                    .ok()
                    .and_then(|i| random.checked_shr(i))
                    .is_some_and(|bits| bits & 1 != 0);
                (!marked).then_some(answer)
            })
    }

    /// Each recorded answer and whether it encodes a hidden pick instead of an option index.
    pub(crate) fn recorded_answers(&self) -> impl Iterator<Item = (L::Index, bool)> + '_ {
        let mut hidden = self.hidden;
        self.record.iter().map(move |&answer| {
            let is_hidden = hidden & 1 != 0;
            hidden >>= 1;
            (answer, is_hidden)
        })
    }
}

/// The record's entry for a hidden pick of `slot`, or of nothing ([`Resolving`], "Hidden
/// picks"): 0 for nothing, else one more than the slot's index.
#[inline]
pub fn hidden_pick_answer<L: Layout>(slot: Option<L::Slot>) -> L::Index {
    let n = slot.map_or(0, |slot| slot.index() + 1);
    L::Index::try_from(n)
        .ok()
        .expect("a slot's index and one more fit an index")
}

/// The slot a hidden pick's record entry names ([`hidden_pick_answer`]).
#[inline]
pub fn hidden_pick_of<L: Layout>(answer: L::Index) -> Option<L::Slot> {
    let n: usize = answer.into();
    n.checked_sub(1).map(L::Slot::from_index)
}
