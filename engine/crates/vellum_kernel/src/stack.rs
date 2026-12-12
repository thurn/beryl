//! The records of the stack and of the triggers waiting to go on it (architecture §4.2):
//! plain data the rules build and the state stores, with the mutators that file them (the
//! crate's contract, "Mutators").
//!
//! Implements: none. Stores stack entries, their targets and pending abilities.
//!
//! A spell is on the stack twice: its object is in the stack zone, which the zone move keeps
//! ([`State::move_object`]), and its [`StackEntry`] is in the stack's queue, which these
//! mutators keep. The entry goes on once the object is there and comes off before the object
//! leaves; the invariants hold a state to it ([`crate::invariants`]).

use vellum_card::{Castings, FaceAbility, FaceIx, ModePicks, SpecIx};

use crate::bitboard::Bitboard;
use crate::event::Sink;
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Number, Queue, Small};
use crate::object::ObjectRef;
use crate::reference::Spell;
use crate::stacks::TriggerBatch;
use crate::state::State;
use crate::table::GameTable;

mod carried;
mod damage;
mod modes;
mod places;
mod spent;
mod transform;
mod triggered;
mod yields;
pub(crate) use carried::{CARRIED_OBJECTS, CarriedObject};
pub use carried::{DelayedTrigger, TriggerInfo};
pub use damage::DamageShares;
pub(crate) use damage::{STACK_DAMAGE_ROWS, StackDamage};
pub use places::{TargetPlace, TargetPlaces, placed};
pub use spent::{ManaAmounts, Spent, SpentMana};
pub use transform::AbilityController;
pub use triggered::TriggeredAbility;
/// The number of targets a stack entry holds inline in [`Small`].
pub const TARGETS: usize = 8;

/// One chosen target: an object, a player or an ability on the stack, and the instance of the
/// word "target" it was chosen for (an index into the ability's target specs).
///
/// Four bytes, where an enum of an [`ObjectRef`], a [`Seat`] and a place beside the spec
/// would take six: `slot` says whether it is an object, and `rest` is what else names it. No
/// field is public, so [`Target::object`], [`Target::player`] and [`Target::ability`] are the
/// only way in and [`Target::as_object`], [`Target::as_player`] and [`Target::as_ability`]
/// the only way out, and `rest` is never read as the wrong one.
///
/// An ability is named by its place on the stack, counted from the bottom, since stack
/// entries have no identity of their own: a field in each entry would be copied in every
/// rollout. Only an entry above an ability can name it, so the names change only when an
/// entry below the top leaves, and [`State::take_off_stack`] repairs them then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target<L: Layout = Small> {
    spec: SpecIx,
    /// The targeted object's slot; none for a player or an ability.
    slot: Option<L::Slot>,
    /// The targeted object's incarnation; the targeted player's seat; or, with
    /// [`Target::ABILITY`] set, the targeted ability's place on the stack, or
    /// [`Target::GONE`] once it has left.
    rest: u16,
}

const _: () = assert!(size_of::<Target<Small>>() == 4);

/// The fields in order, as a derived `Hash` would; a canonical hash reads an object's
/// incarnation as how long ago it was current ([`crate::repeats`]).
impl<L: Layout> std::hash::Hash for Target<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.spec.hash(h);
        self.slot.hash(h);
        match self.slot {
            Some(slot) => crate::repeats::reference(slot.index(), self.rest).hash(h),
            None => self.rest.hash(h),
        }
    }
}

/// What an ability target names: its entry's place on the stack, counted from the bottom, or
/// nothing, once that entry has left the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbilityTarget {
    At(usize),
    /// The ability has left the stack, which makes it an illegal target
    /// (see [CR 608.2b]): "A target that's no longer in the zone it was in when it was targeted
    /// is illegal."
    ///
    /// [CR 608.2b]: https://yawgatog.com/resources/magic-rules/#R6082b
    Gone,
}

impl<L: Layout> Target<L> {
    /// The bit of `rest` that marks an ability.
    const ABILITY: u16 = 0x8000;
    /// `rest` for an ability that has left the stack.
    const GONE: u16 = u16::MAX;

    #[inline]
    pub fn object(spec: SpecIx, object: ObjectRef<L>) -> Target<L> {
        Target {
            spec,
            slot: Some(object.slot),
            rest: object.incarnation,
        }
    }

    #[inline]
    pub fn player(spec: SpecIx, player: Seat) -> Target<L> {
        Target {
            spec,
            slot: None,
            rest: u16::from(player.get()),
        }
    }

    /// The activated or triggered ability at `place` on the stack, counted from the bottom.
    #[inline]
    pub fn ability(spec: SpecIx, place: usize) -> Target<L> {
        let place = u16::try_from(place).expect("a stack place fits in 15 bits");
        assert!(place < Self::GONE & !Self::ABILITY, "a stack place fits");
        Target {
            spec,
            slot: None,
            rest: Self::ABILITY | place,
        }
    }

    /// The instance of the word "target" it was chosen for.
    #[inline]
    pub fn spec(self) -> SpecIx {
        self.spec
    }

    /// The same target numbered in the target list of one mode.
    #[must_use]
    pub fn with_spec(self, spec: SpecIx) -> Self {
        Self { spec, ..self }
    }

    /// The targeted object, if it is one.
    #[inline]
    pub fn as_object(self) -> Option<ObjectRef<L>> {
        self.slot.map(|slot| ObjectRef {
            slot,
            incarnation: self.rest,
        })
    }

    /// The targeted player, if it is one.
    #[inline]
    pub fn as_player(self) -> Option<Seat> {
        if self.slot.is_some() {
            return None;
        }
        // Ability targets pack a high bit into this field. Only a bare seat index names a seat.
        u8::try_from(self.rest).ok().and_then(Seat::try_new)
    }

    /// The targeted ability, if it is one.
    #[inline]
    pub fn as_ability(self) -> Option<AbilityTarget> {
        match self.slot {
            None if self.rest == Self::GONE => Some(AbilityTarget::Gone),
            None if self.rest & Self::ABILITY != 0 => {
                Some(AbilityTarget::At(usize::from(self.rest & !Self::ABILITY)))
            }
            _ => None,
        }
    }

    /// The same target after the entry at `removed` left the stack from below the top: one
    /// that named it is gone, one that named a higher place names the place one lower, and
    /// any other is unchanged.
    #[inline]
    #[must_use]
    pub(crate) fn after_removal(self, removed: usize) -> Target<L> {
        match self.as_ability() {
            Some(AbilityTarget::At(place)) if place == removed => Target {
                rest: Self::GONE,
                ..self
            },
            Some(AbilityTarget::At(place)) if place > removed => {
                Target::ability(self.spec, place - 1)
            }
            Some(AbilityTarget::At(_) | AbilityTarget::Gone) | None => self,
        }
    }

    /// The same target in another layout: an ability's place and a player's seat are the
    /// same in every layout.
    #[inline]
    pub(crate) fn with_slot<M: Layout>(self, slot: Option<M::Slot>) -> Target<M> {
        Target {
            spec: self.spec,
            slot,
            rest: self.rest,
        }
    }
}

/// An ability of a card, as it exists on the stack or waiting to go on it.
///
/// `A` says which abilities it can be: a [`FaceAbility`] for an activated ability, which may
/// be one another object grants, or a [`TriggeredAbility`] for a triggered ability, one of the
/// face's own, one a copy exception gives ([`vellum_card::CopyChange::Has`]), or one a casting
/// option creates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AbilityRef<L: Layout = Small, A = FaceAbility> {
    /// The object with the ability; an emblem's ability has none.
    pub source: Option<ObjectRef<L>>,
    /// The game index and face of the card that has the ability, which outlast the source
    /// (see [CR 113.7a]): "Once activated or triggered, an ability exists on the stack
    /// independently of its source."
    ///
    /// [CR 113.7a]: https://yawgatog.com/resources/magic-rules/#R1137a
    pub card: L::Card,
    pub face: FaceIx,
    pub ability: A,
    /// The player who activated the ability, or who controlled its source when it triggered
    /// (see [CR 603.3a]).
    ///
    /// [CR 603.3a]: https://yawgatog.com/resources/magic-rules/#R6033a
    pub controller: AbilityController<L>,
}

/// What a [`StackEntry`] is: a spell, an activated ability or a triggered ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackItem<L: Layout = Small> {
    /// A spell: its card, in the stack zone, who controls it, the characteristics cast and their
    /// casting options paid.
    Spell {
        object: ObjectRef<L>,
        controller: Seat,
        card: L::Card,
        face: FaceIx,
        costs: Castings,
    },
    /// An activated ability (see CR 602.2a), and the modes chosen as it was activated if it
    /// is modal (see CR 700.2a); a spell's are a memo of its object ([`State::entry_modes`]).
    Activated { of: AbilityRef<L>, modes: ModePicks },
    /// A triggered ability, and what it triggered on (see CR 603.3).
    Triggered {
        of: AbilityRef<L, TriggeredAbility>,
        info: TriggerInfo<L>,
    },
}

/// The value a fixed queue's unused places hold. No rule reads it.
impl<L: Layout> Default for StackItem<L> {
    fn default() -> Self {
        StackItem::Activated {
            of: AbilityRef {
                source: None,
                card: L::Card::default(),
                face: FaceIx::default(),
                ability: FaceAbility::own(0),
                controller: Seat::default().into(),
            },
            modes: ModePicks::default(),
        }
    }
}

/// A spell or ability on the stack (see [CR 405.1]): "When a spell is cast, the physical card is
/// put on the stack (see rule 601.2a). When an ability is activated or triggers, it goes on
/// top of the stack without any card associated with it".
///
/// [CR 405.1]: https://yawgatog.com/resources/magic-rules/#R4051
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StackEntry<L: Layout = Small> {
    pub item: StackItem<L>,
    pub targets: L::Queue<Target<L>, TARGETS>,
    /// The announced value of X (see [CR 107.3a]), or for an enters ability the X of its spell
    /// (see [CR 107.3m]). Spells and abilities both have one.
    ///
    /// [CR 107.3a]: https://yawgatog.com/resources/magic-rules/#R1073a
    /// [CR 107.3m]: https://yawgatog.com/resources/magic-rules/#R1073m
    pub x: L::Count,
    /// The text changes the ability's wording was read through when activated or triggered
    /// ([`State::entry_words`]): [`AS_PRINTED`], [`READ_NOW`],
    /// or the number of one of the state's captured sets, from 1. A spell reads its own words
    /// as they are now, whatever this holds.
    pub words: u8,
    /// The mana spent on an activated ability's X, where its effect reads it ([`spent`]).
    pub spent: L::Spent,
    pub batch: L::Batch,
}

impl Copy for StackEntry<Small> {}

/// Its fields in order, its words only when they are not [`AS_PRINTED`], as they always are
/// in a game without a text change, and the mana spent on X only where some was: such a game
/// hashes as it did before entries had either (`vellum_bench` pins the hashes of its corpus).
impl<L: Layout> std::hash::Hash for StackEntry<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.item.hash(h);
        self.targets.hash(h);
        self.x.hash(h);
        if self.words != AS_PRINTED {
            self.words.hash(h);
        }
        if L::Spent::SUPPORTED && self.spent != L::Spent::default() {
            self.spent.hash(h);
        }
        self.batch.hash_if_batched(h);
    }
}

/// An ability whose source's text was unchanged as it went on the stack, or whose source's
/// text no effect could change then: every entry's, in a game without a text change.
pub const AS_PRINTED: u8 = 0;

/// An ability that never went on the stack, as a mana ability resolves at once: its words are
/// its source's as they are now.
pub const READ_NOW: u8 = u8::MAX;

impl<L: Layout> StackEntry<L> {
    /// An entry for `item`, with no targets chosen yet and X of 0.
    pub fn new(item: StackItem<L>) -> StackEntry<L> {
        StackEntry {
            item,
            targets: Default::default(),
            x: L::Count::ZERO,
            words: AS_PRINTED,
            spent: L::Spent::default(),
            batch: L::Batch::ONE,
        }
    }

    /// The spell's card, if this is a spell.
    #[inline]
    pub fn spell(&self) -> Option<ObjectRef<L>> {
        match self.item {
            StackItem::Spell { object, .. } => Some(object),
            StackItem::Activated { .. } | StackItem::Triggered { .. } => None,
        }
    }

    /// The spell's card, or the ability's source; an emblem's ability has none.
    #[inline]
    pub fn object(&self) -> Option<ObjectRef<L>> {
        match self.item {
            StackItem::Spell { object, .. } => Some(object),
            StackItem::Activated { of, .. } => of.source,
            StackItem::Triggered { of, .. } => of.source,
        }
    }

    /// The ability's source, if this is an ability that has one; never a spell's card.
    #[inline]
    pub fn source(&self) -> Option<ObjectRef<L>> {
        match self.item {
            StackItem::Spell { .. } => None,
            StackItem::Activated { of, .. } => of.source,
            StackItem::Triggered { of, .. } => of.source,
        }
    }

    /// Who controls the spell or ability.
    #[inline]
    pub fn controller(&self) -> Seat {
        match self.item {
            StackItem::Spell { controller, .. } => controller,
            StackItem::Activated { of, .. } => of.controller.seat(),
            StackItem::Triggered { of, .. } => of.controller.seat(),
        }
    }

    /// The game index of the spell's card, or of the card that has the ability.
    #[inline]
    pub fn card(&self) -> L::Card {
        match self.item {
            StackItem::Spell { card, .. } => card,
            StackItem::Activated { of, .. } => of.card,
            StackItem::Triggered { of, .. } => of.card,
        }
    }

    /// The face of [`StackEntry::card`] the spell was cast as, or that has the ability.
    #[inline]
    pub fn face(&self) -> FaceIx {
        match self.item {
            StackItem::Spell { face, .. } => face,
            StackItem::Activated { of, .. } => of.face,
            StackItem::Triggered { of, .. } => of.face,
        }
    }

    /// The card face's own or granted ability. Spells and triggers from casting options
    /// have no such ability.
    #[inline]
    pub fn ability(&self) -> Option<FaceAbility> {
        match self.item {
            StackItem::Spell { .. } => None,
            StackItem::Activated { of, .. } => Some(of.ability),
            StackItem::Triggered { of, .. } => of.ability.face_ability(),
        }
    }

    /// The ability that resolves for this entry: a spell's ability, by the casting options it
    /// was cast with, or the ability of the card's face. `None` for a spell with no ability,
    /// a permanent spell.
    #[inline]
    pub fn ability_in(&self, t: &GameTable) -> Option<&'static vellum_card::Ability> {
        let face = t.def(self.card()).face(self.face());
        match self.item {
            StackItem::Spell { costs, .. } => face.spell_ability_with(costs),
            StackItem::Activated { of, .. } => Some(face.ability(of.ability)),
            StackItem::Triggered { of, .. } => Some(of.ability.of_face(face)),
        }
    }

    /// What a triggered ability triggered on, if this is one.
    #[inline]
    pub fn info(&self) -> Option<&TriggerInfo<L>> {
        match &self.item {
            StackItem::Triggered { info, .. } => Some(info),
            StackItem::Spell { .. } | StackItem::Activated { .. } => None,
        }
    }

    /// The casting options a spell's face was cast with; none for an ability.
    #[inline]
    pub fn costs(&self) -> Castings {
        match self.item {
            StackItem::Spell { costs, .. } => costs,
            StackItem::Activated { .. } | StackItem::Triggered { .. } => Castings::NONE,
        }
    }

    /// Its spell's card or ability's source, its object targets, and the object it triggered on.
    #[inline]
    pub fn object_references(&self) -> impl Iterator<Item = ObjectRef<L>> + '_ {
        let objects = [self.object(), self.info().and_then(|info| info.object)];
        let targets = self.targets.iter().filter_map(|target| target.as_object());
        objects.into_iter().flatten().chain(targets)
    }

    /// The slots it names ([`State::named`]).
    #[inline]
    pub(crate) fn names(&self) -> Bitboard<L::Slot> {
        self.object_references().map(|r| r.slot).collect()
    }
}

/// An ability that has triggered and waits to be put on the stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PendingTrigger<L: Layout = Small> {
    /// The ability, among the face's own or, for one a copy exception gives, its grants.
    pub of: AbilityRef<L, TriggeredAbility>,
    pub info: TriggerInfo<L>,
    /// The captured wording of a granted ability as it triggered, if it had one.
    /// Uses the same indices as [`StackEntry::words`].
    pub words: Option<u8>,
    pub batch: L::Batch,
}

impl<L: Layout> std::hash::Hash for PendingTrigger<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.of.hash(h);
        self.info.hash(h);
        if let Some(words) = self.words {
            words.hash(h);
        }
        self.batch.hash_if_batched(h);
    }
}

impl<L: Layout> PendingTrigger<L> {
    /// Its source and the object its event names.
    #[inline]
    pub fn object_references(&self) -> impl Iterator<Item = ObjectRef<L>> {
        [self.of.source, self.info.object].into_iter().flatten()
    }

    /// The slots it names ([`State::named`]): its source and the object it triggered on.
    #[inline]
    pub(crate) fn names(&self) -> Bitboard<L::Slot> {
        self.object_references().map(|r| r.slot).collect()
    }
}

impl<L: Layout> State<L> {
    /// The slots the stack's entries and the delayed triggered abilities name: a part of
    /// [`State::named`], which says what the rule is.
    pub(crate) fn named_by_stack(&self) -> Bitboard<L::Slot> {
        let mut named: Bitboard<L::Slot> = self
            .carried_objects
            .iter()
            .map(|row| row.object.slot)
            .collect();
        for entry in self.stack.iter() {
            named |= entry.names();
        }
        for trigger in self.delayed.iter() {
            named |= trigger.object_references().map(|r| r.slot).collect();
        }
        named
    }

    /// The slots the abilities that have triggered and wait to be put on the stack name:
    /// the other part.
    pub(crate) fn named_by_waiting_triggers(&self) -> Bitboard<L::Slot> {
        let mut named = Bitboard::EMPTY;
        for trigger in self.triggers.iter() {
            named |= trigger.names();
        }
        named
    }

    /// The delayed triggered abilities waiting for their moment
    /// (see [CR 603.7](https://yawgatog.com/resources/magic-rules/#R6037)).
    #[inline]
    pub fn delayed(&self) -> &[DelayedTrigger<L>] {
        self.delayed.as_slice()
    }

    /// Puts a spell or ability on top of the stack
    /// (see [CR 405.2](https://yawgatog.com/resources/magic-rules/#R4052)): "Each time an object
    /// is put on the stack, it's put on top of all objects already there." A spell's card is
    /// in the stack zone already (see [CR 601.2a](https://yawgatog.com/resources/magic-rules/#R6012a)).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn put_on_stack(&mut self, sink: &mut Sink<L>, entry: StackEntry<L>) -> Result<(), Full> {
        self.put_on_stack_with_words(sink, entry, None)
    }

    /// Puts an entry on the stack with its word map already captured, if provided.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn put_on_stack_with_words(
        &mut self,
        sink: &mut Sink<L>,
        mut entry: StackEntry<L>,
        words: Option<u8>,
    ) -> Result<(), Full> {
        debug_assert!(
            entry
                .spell()
                .is_none_or(|spell| self.spell(spell).is_some()),
            "a spell's entry without its card on the stack"
        );
        if let Some(words) = words {
            entry.words = words;
        } else if self.keeps_words() {
            self.words_on_stack(&mut entry)?;
        }
        self.stack.push(entry)?;
        // A player who passed on a trigger is asked again once anything joins the stack.
        self.forget_yields();
        sink.arrived(|| {
            self.stack
                .as_slice()
                .last()
                .cloned()
                .expect("the entry just put")
        });
        Ok(())
    }

    /// Takes the top of the stack, to resolve it
    /// (see [CR 608.1](https://yawgatog.com/resources/magic-rules/#R6081): "the spell or ability
    /// on top of the stack resolves") or because nothing legal can be chosen for a triggered
    /// ability going on it
    /// (see [CR 603.3d](https://yawgatog.com/resources/magic-rules/#R6033d): "the ability is
    /// simply removed from the stack"). A spell's card stays in the stack zone until the
    /// rules move it. The caller tells the sink which it was ([`Sink::enter_resolution`],
    /// [`Sink::departed`]).
    #[inline]
    pub fn take_top_of_stack(&mut self) -> Option<StackEntry<L>> {
        let entry = self.stack.pop();
        if !self.stack_damage.is_empty() {
            self.take_top_damage();
        }
        entry
    }

    /// The entry of a spell still on the stack. A spell being resolved has already lost
    /// its entry, even though its object is still in the stack zone.
    #[inline]
    pub fn spell_entry(&self, spell: Spell<L>) -> Option<&StackEntry<L>> {
        self.spell_position(spell)
            .map(|position| &self.stack.as_slice()[position])
    }

    #[inline]
    fn spell_position(&self, spell: Spell<L>) -> Option<usize> {
        let object = spell.into();
        self.stack
            .iter()
            .position(|entry| entry.spell() == Some(object))
    }

    /// Takes a spell's entry off the stack, wherever in it the spell is, for the rules to
    /// move its card elsewhere without its resolving: countered, returned to a hand, put
    /// into a library, exiled. Nothing if the spell is not on the stack. The ability targets
    /// of the entries above it are repaired, as [`Target`] says. The entry says where
    /// such a spell goes, which is the rules' to read; its card leaves the stack zone with
    /// the move that must follow. The sink is told it left.
    /// What a waiting ability can read of the departed spell is kept
    /// ([`State::departed_spell`]). [`Full`] if that table has no room.
    #[inline]
    pub fn take_off_stack(
        &mut self,
        t: &GameTable,
        sink: &mut Sink<L>,
        spell: Spell<L>,
    ) -> Result<Option<StackEntry<L>>, Full> {
        let Some(i) = self.spell_position(spell) else {
            return Ok(None);
        };
        let (entry, shares) = self.remove_from_stack(sink, i);
        self.keep_departed_spell(t, spell, &entry, shares)?;
        Ok(Some(entry))
    }

    /// Takes the activated or triggered ability at `place` off the stack, counted from the
    /// bottom, for an effect that counters it (see [CR 701.6a]): "To counter a spell or ability
    /// means to cancel it, removing it from the stack." Nothing if no ability is there. The
    /// sink is told it left.
    ///
    /// [CR 701.6a]: https://yawgatog.com/resources/magic-rules/#R7016a
    #[inline]
    pub fn take_ability_off_stack(
        &mut self,
        sink: &mut Sink<L>,
        place: usize,
    ) -> Option<StackEntry<L>> {
        let entry = self.stack.as_slice().get(place)?;
        entry
            .spell()
            .is_none()
            .then(|| self.remove_from_stack(sink, place).0)
    }

    /// Removes the entry at `i`, wherever in the stack it is, and repairs the ability targets
    /// of the entries above it, the only ones that can name it or a place above it
    /// ([`Target::after_removal`]), and the stack places triggers name. A target that named the removed entry is gone, which the
    /// rules read as illegal (see [CR 608.2b]): "A target that's no longer in the zone it was in
    /// when it was targeted is illegal." Removing the top entry repairs nothing.
    ///
    /// [CR 608.2b]: https://yawgatog.com/resources/magic-rules/#R6082b
    fn remove_from_stack(
        &mut self,
        sink: &mut Sink<L>,
        i: usize,
    ) -> (StackEntry<L>, DamageShares<L>) {
        sink.departed(|| i);
        let removed = self.stack.remove(i);
        let shares = self.remove_stack_damage(i);
        for entry in &mut self.stack.as_mut_slice()[i..] {
            for target in entry.targets.as_mut_slice() {
                *target = target.after_removal(i);
            }
        }
        self.repair_stack_entries(i, false);
        if !self.departed_spells.is_empty() {
            self.repair_departed_targets(i);
        }
        self.settle_captured_words();
        (removed, shares)
    }

    /// Announces the value of X for the spell or ability being cast, the top of the stack
    /// (see CR 601.2b).
    #[inline]
    pub fn announce_x(&mut self, x: L::Count) {
        self.casting_mut().x = x;
    }

    /// Records a paid casting option on the spell at the top of the stack
    /// (see [CR 601.2i](https://yawgatog.com/resources/magic-rules/#R6012i)):
    /// "Once the steps described in 601.2a–h are completed ... the spell becomes cast."
    ///
    /// # Panics
    /// Panics when the top of the stack is not a spell or the index is out of range.
    pub fn record_paid_option(&mut self, index: u8) {
        let StackItem::Spell { costs, .. } = &mut self.casting_mut().item else {
            unreachable!("only a spell has casting options");
        };
        *costs = costs.with(index);
    }

    /// Announces a target of the spell or ability being cast, the top of the stack
    /// (see [CR 601.2c](https://yawgatog.com/resources/magic-rules/#R6012c)): "The player
    /// announces their choice of an appropriate object or player for each target the spell
    /// requires."
    #[inline]
    pub fn announce_target(&mut self, target: Target<L>) -> Result<(), Full> {
        self.casting_mut().targets.push(target)
    }

    pub(crate) fn casting_mut(&mut self) -> &mut StackEntry<L> {
        self.stack
            .as_mut_slice()
            .last_mut()
            .expect("the spell or ability being cast")
    }

    /// Queues a triggered ability waiting for the stack (see [CR 603.3](https://yawgatog.com/resources/magic-rules/#R6033)).
    /// One whose controller has left the game is not queued.
    #[inline]
    pub fn queue_trigger(&mut self, trigger: PendingTrigger<L>) -> Result<(), Full> {
        if self.controller_left(&trigger) {
            return Ok(());
        }
        if L::Batch::SUPPORTED {
            return self.queue_trigger_batched(trigger);
        }
        self.triggers.push(trigger)
    }

    /// Queues a waiting trigger as an entry of its own, never coalescing it into an identical
    /// one, as [`crate::Small`] keeps them. For a game whose table has no batches
    /// ([`crate::GameTable::without_batches`]), so that a [`crate::Large`] game asks about
    /// identical triggers one at a time, as the same game in [`crate::Small`] does.
    #[inline]
    pub fn queue_trigger_apart(&mut self, trigger: PendingTrigger<L>) -> Result<(), Full> {
        if self.controller_left(&trigger) {
            return Ok(());
        }
        self.triggers.push(trigger)
    }

    /// Takes the waiting trigger at `index` among [`State::triggers`] (see CR 603.3b).
    #[inline]
    pub fn take_trigger(&mut self, index: usize) -> PendingTrigger<L> {
        self.triggers.remove(index)
    }

    /// Whether `trigger`'s controller has left the game, so that it is never put on the stack
    /// (see [CR 800.4d]): "If a triggered ability that would be controlled by a player who has
    /// left the game would be put onto the stack, it isn't put on the stack." Always false in
    /// [`crate::Small`].
    ///
    /// [CR 800.4d]: https://yawgatog.com/resources/magic-rules/#R8004d
    #[inline]
    pub(crate) fn controller_left(&self, trigger: &PendingTrigger<L>) -> bool {
        self.has_departures() && !self.players().contains(trigger.of.controller.seat())
    }

    /// Ends the triggered abilities waiting for the stack and the delayed triggered abilities
    /// that `player` controls, who has left the game (see CR 800.4d).
    #[cold]
    #[inline(never)]
    pub fn discard_triggers_of(&mut self, player: Seat) {
        self.triggers.retain(|tr| tr.of.controller.seat() != player);
        self.delayed.retain(|d| d.of.controller.seat() != player);
    }

    /// See [CR 725.1a](https://yawgatog.com/resources/magic-rules/#R7251a): waiting triggers
    /// cease to exist; delayed abilities keep waiting.
    pub fn discard_waiting_triggers(&mut self) {
        self.triggers.clear();
    }

    /// Fires due delayed triggers in creation order (see [CR 603.7b](https://yawgatog.com/resources/magic-rules/#R6037b)).
    #[inline]
    pub fn fire_delayed(
        &mut self,
        mut due: impl FnMut(&DelayedTrigger<L>) -> bool,
    ) -> Result<(), Full> {
        self.fire_delayed_with(|d| due(d).then_some(d.info))
    }

    /// [`State::fire_delayed`], where `due` also says what each due trigger triggered on: what
    /// it carried, or a new incarnation of it.
    #[inline]
    pub fn fire_delayed_with(
        &mut self,
        mut due: impl FnMut(&DelayedTrigger<L>) -> Option<TriggerInfo<L>>,
    ) -> Result<(), Full> {
        let mut i = 0;
        while i < self.delayed.len() {
            let d = self.delayed.as_slice()[i];
            if let Some(info) = due(&d) {
                self.delayed.remove(i);
                self.triggers.push(PendingTrigger {
                    of: d.of,
                    info,
                    words: None,
                    batch: L::Batch::ONE,
                })?;
            } else {
                i += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
