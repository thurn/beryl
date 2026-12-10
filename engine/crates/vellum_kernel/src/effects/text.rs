//! Text-changing effects ([CR 612.1]): "Some continuous effects change an object’s text.
//! This can apply to any words or symbols printed on that object, but generally affects only
//! that object’s rules text (which appears in its text box) and/or the text that appears in
//! its type line."
//!
//! Each is an entry of the Effects store on one object, a spell or a permanent, whose payload
//! is one [`TextChange`]. [`State::words_of`] composes the entries on an object, in the order
//! they began (see [CR 613.7]: "An effect with an earlier timestamp is applied before an effect
//! with a later timestamp"), into the [`Words`] every reader of a word of its text takes. With
//! no text change in force anywhere, as nearly every game goes, that is one AND.
//!
//! Text changes are applied in layer 3 (see [CR 613.1c]): "Layer 3: Text-changing effects are
//! applied." Nothing reads a word before layer 3 does, so the words are applied wherever
//! they are read rather than as a pass of the layers: layer 1's copiable values hold words
//! as printed, and layer 4 on reads them through [`State::words_of`].
//!
//! A change on a permanent spell goes on with the permanent it becomes (see [CR 400.7a]), as
//! a layer change on one does (`super::while_controlled`):
//! "Effects from spells, activated abilities, and triggered abilities that change the
//! characteristics or controller of a permanent spell on the stack continue to apply to the
//! permanent that spell becomes."
//!
//! An ability keeps its wording after it is activated or triggered (see [CR 113.7a]):
//! "Once activated or triggered, an ability exists on the stack independently of its source."
//! The state shares captured word maps between stack entries and waiting granted triggers.
//!
//! [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
//! [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
//! [CR 613.7]: https://yawgatog.com/resources/magic-rules/#R6137
//! [CR 613.1c]: https://yawgatog.com/resources/magic-rules/#R6131c
//! [CR 400.7a]: https://yawgatog.com/resources/magic-rules/#R4007a
//!
//! Implements: CR 612.1

use vellum_card::Words;

use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::stack::{AS_PRINTED, READ_NOW, StackEntry};
use crate::state::State;

use super::{Affects, Continuous, ContinuousEffect, Kinds, Payload};

/// The most text and layer changes a spell carries onto the battlefield in a [`crate::Small`] game.
/// One past it stalls the game into [`crate::Large`].
const CARRIED: usize = 4;

/// The text and layer changes a permanent spell carries onto the battlefield, read before the move ends
/// what the stores hold about it.
pub(crate) type Carried<L> = <L as Layout>::Queue<ContinuousEffect<L>, CARRIED>;

impl<L: Layout> State<L> {
    /// The text changes on the object in `slot` ([CR 612.1]): what the color words and
    /// subtypes its printed text and type line name read as. Every reader of a word an
    /// object's text names takes these ([`vellum_card::words`]). One AND while no text change
    /// is in force.
    ///
    /// The changes compose in the order they began. The map has an entry for each basic
    /// land type word, so applying another substitution cannot run out of room.
    ///
    /// [CR 612.1]: https://yawgatog.com/resources/magic-rules/#R6121
    #[inline]
    pub fn words_of(&self, slot: L::Slot) -> Words {
        if self.effects.kinds.0 & Kinds::TEXT == 0 {
            return Words::NONE;
        }
        self.changed_words(slot)
    }

    /// [`State::words_of`] while some text change is in force. Every entry about a slot is
    /// about its current object (the store's invariant), so the slot names the object.
    #[cold]
    #[inline(never)]
    fn changed_words(&self, slot: L::Slot) -> Words {
        self.effects
            .entries
            .iter()
            .fold(Words::NONE, |words, e| match (e.affected, e.payload) {
                (Affects::Object { slot: on, .. }, Payload::Text(change)) if on == slot => {
                    words.changing(change)
                }
                _ => words,
            })
    }

    /// The text changes and layer changes on the spell in `slot`, which it carries onto the
    /// battlefield (see CR 400.7a). Empty while neither is in force on any object.
    ///
    /// # Errors
    ///
    /// When the spell has more than [`CARRIED`] of them.
    #[cold]
    #[inline(never)]
    pub(crate) fn carried_effects(&self, slot: L::Slot) -> Result<Carried<L>, Full> {
        let mut carried = Carried::<L>::default();
        for &e in self.effects.of(Kinds::TEXT | Kinds::LAYER) {
            if matches!((e.affected, e.payload), (Affects::Object { slot: on, .. }, Payload::Text(_) | Payload::Layer(_)) if on == slot)
            {
                carried.push(e)?;
            }
        }
        Ok(carried)
    }

    /// Puts the changes a spell carried back on the permanent now in `slot`, each with the
    /// timestamp and duration it began with.
    #[cold]
    #[inline(never)]
    pub(crate) fn carry_effects(
        &mut self,
        slot: L::Slot,
        carried: &Carried<L>,
    ) -> Result<(), Full> {
        let object = self.object_ref(slot);
        for e in carried.iter() {
            let effect = match e.payload {
                Payload::Text(change) => Continuous::Text(object, change),
                Payload::Layer(change) => match self.permanent_at(slot) {
                    Some(permanent) => Continuous::Layer(permanent, change),
                    None => continue,
                },
                Payload::Move(_)
                | Payload::Rule(_)
                | Payload::Cast(_)
                | Payload::Cost(_)
                | Payload::Regeneration
                | Payload::Prevent(_)
                | Payload::Copy(_)
                | Payload::Control(_)
                | Payload::ExtraTurn(_)
                | Payload::Mana(_) => continue,
            };
            self.push_effect(e.source, effect, e.duration, e.timestamp)?;
        }
        Ok(())
    }

    /// The words a spell or ability on the stack reads its text through: a spell's own, as
    /// they are now, and an ability's captured words (see CR 113.7a).
    #[inline]
    pub fn entry_words(&self, entry: &StackEntry<L>) -> Words {
        match entry.spell() {
            Some(spell) => self.words_of(spell.slot),
            None => self.words_by(entry.source().map(|r| r.slot), entry.words),
        }
    }

    /// The words named by `words`, a [`StackEntry::words`], of the ability whose source is in
    /// `source`: as printed, a captured set, or for [`READ_NOW`] its source's now. One AND while
    /// no text change is in force, whatever `words` is.
    #[inline]
    pub fn words_by(&self, source: Option<L::Slot>, words: u8) -> Words {
        if self.effects.kinds.0 & Kinds::TEXT == 0 && self.captured_words.is_empty() {
            return Words::NONE;
        }
        match words {
            AS_PRINTED => Words::NONE,
            READ_NOW => source.map_or(Words::NONE, |slot| self.changed_words(slot)),
            n => self
                .captured_words
                .as_slice()
                .get(usize::from(n - 1))
                .copied()
                .unwrap_or_else(|| source.map_or(Words::NONE, |slot| self.changed_words(slot))),
        }
    }

    /// Whether a text change is in force on any object: what the layers test once before
    /// reading any permanent's type line through its words.
    #[inline]
    pub fn changes_text(&self) -> bool {
        self.effects.kinds.0 & Kinds::TEXT != 0
    }

    /// Notes in `entry`, an ability about to go on the stack, the words of its source now.
    /// Nothing while no text change is in force: the entry's words are as printed already
    /// ([`AS_PRINTED`]), and a change that begins after it is on the stack changes nothing of
    /// it.
    ///
    /// # Errors
    ///
    /// When the abilities on the stack already keep [`crate::state::CAPTURED_WORDS`] other sets.
    #[inline]
    pub(crate) fn capture_words(&mut self, entry: &mut StackEntry<L>) -> Result<(), Full> {
        if self.effects.kinds.0 & Kinds::TEXT == 0 {
            return Ok(());
        }
        let Some(source) = entry.source() else {
            return Ok(());
        };
        entry.words = self.capture_ability_words(self.words_of(source.slot))?;
        Ok(())
    }

    /// The index by which a stack entry or waiting trigger names `words`. Kept until
    /// the stack is empty and no waiting trigger names a captured map.
    ///
    /// # Errors
    ///
    /// When the layout has no more room for distinct word maps.
    #[cold]
    #[inline(never)]
    pub fn capture_ability_words(&mut self, words: Words) -> Result<u8, Full> {
        if words.is_none() {
            return Ok(AS_PRINTED);
        }
        let kept = &mut self.captured_words;
        let at = if let Some(at) = kept.as_slice().iter().position(|&w| w == words) {
            at
        } else {
            // Indices 1..=254 name captured sets; 0 is AS_PRINTED and 255 is READ_NOW.
            if kept.len() >= usize::from(READ_NOW) - 1 {
                return Err(Full::here());
            }
            kept.push(words)?;
            kept.len() - 1
        };
        u8::try_from(at + 1).map_err(|_| Full::here())
    }

    /// Whether a text change is in force or the stack's abilities keep a set of them: the
    /// one test [`State::put_on_stack`] makes in a game without a text change.
    #[inline]
    pub(crate) fn keeps_words(&self) -> bool {
        self.effects.kinds.0 & Kinds::TEXT != 0 || !self.captured_words.is_empty()
    }

    /// Settles the kept sets of text changes and notes in `entry` its source's words, as
    /// `entry` goes on the stack ([`State::keeps_words`]). Out of line: only a game with a
    /// text change comes here.
    ///
    /// # Errors
    ///
    /// When the abilities on the stack already keep [`crate::state::CAPTURED_WORDS`] other sets.
    #[cold]
    #[inline(never)]
    pub(crate) fn words_on_stack(&mut self, entry: &mut StackEntry<L>) -> Result<(), Full> {
        self.settle_captured_words();
        self.capture_words(entry)
    }

    /// Clears captured text once neither the stack nor a waiting trigger can read it.
    #[inline]
    pub fn settle_captured_words(&mut self) {
        if !self.captured_words.is_empty()
            && self.stack.is_empty()
            && !self
                .triggers
                .iter()
                .any(|tr| tr.words.is_some_and(|w| w != AS_PRINTED))
        {
            self.captured_words.clear();
        }
    }
}

/// [`crate::table::land_mana`] when `words` changes a subtype word. Out of line: only a game with a
/// text change comes here.
#[cold]
#[inline(never)]
pub(crate) fn changed_land_mana(face: &vellum_card::Face, words: &Words, written: u8) -> u8 {
    let printed = vellum_card::BasicLandTypes::of(face.subtypes.read(&Words::NONE));
    let types = vellum_card::BasicLandTypes::of(face.subtypes.read(words));
    // A written ability of a land type the face no longer has went with the type.
    types.mana().intrinsic_mana() & !(written & !printed.minus(types).mana().intrinsic_mana())
}
