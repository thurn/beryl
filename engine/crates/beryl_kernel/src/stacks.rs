//! Copy-on-write token stacks and batched triggers for [`crate::Large`] states.
//!
//! Implements: none. Stores token stack multiplicities and trigger batch counts.
//!
//! Only [`crate::Large`] holds stacks or batches: [`crate::Small`] uses `()` for
//! [`Layout::Multiplicity`], [`Layout::StackedMask`], and [`Layout::Batch`], so
//! `State<Small>` pays zero bytes and zero branches on hot paths.

use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::num::NonZeroU64;

use beryl_card::{FaceIx, Zone};

use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::ids::{LargeSlot, Seat, SlotId};
use crate::layout::{Layout, Queue, Small, Table};
use crate::memos::Remembered;
use crate::object::Object;
use crate::query::Copiable;
use crate::state::State;
use crate::table::GameTable;

/// Largest token stack multiplicity or trigger batch count represented in [`crate::Large`].
///
/// Capped at `i64::MAX` so counts always fit in signed 64-bit arithmetic without overflow.
pub const MAX_MULTIPLICITY: u64 = i64::MAX.cast_unsigned();

/// A layout's storage for how many identical tokens a single slot represents
/// ([`Layout::Multiplicity`]).
pub trait TokenMultiplicity: Copy + Default + Debug + Eq + Hash + Send + Sync {
    /// Whether this layout can store a multiplicity greater than 1.
    const SUPPORTED: bool;
    /// A multiplicity of 1, used for ordinary unstacked objects.
    const ONE: Self;

    /// The number of identical objects represented by this slot (at least 1).
    fn get(self) -> u64;

    /// Builds a multiplicity for `count`, clamping to [`MAX_MULTIPLICITY`] in layouts that
    /// support stacks. Returns `None` if `count == 0` or if `count > 1` is unsupported.
    fn of(count: u64) -> Option<Self>;

    /// Hashes the multiplicity only when greater than 1, so unstacked states keep their hash.
    #[inline]
    fn hash_if_stacked<H: Hasher>(self, h: &mut H) {
        if Self::SUPPORTED && self.get() > 1 {
            self.hash(h);
        }
    }
}

/// [`Small`]'s multiplicity: always 1, occupying zero bytes.
impl TokenMultiplicity for () {
    const SUPPORTED: bool = false;
    const ONE: Self = ();

    #[inline]
    fn get(self) -> u64 {
        1
    }

    #[inline]
    fn of(count: u64) -> Option<Self> {
        (count == 1).then_some(())
    }
}

/// [`crate::Large`]'s multiplicity: a non-zero count capped at [`MAX_MULTIPLICITY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StackCount(NonZeroU64);

impl Default for StackCount {
    #[inline]
    fn default() -> Self {
        Self::ONE
    }
}

impl TokenMultiplicity for StackCount {
    const SUPPORTED: bool = true;
    const ONE: Self = StackCount(NonZeroU64::MIN);

    #[inline]
    fn get(self) -> u64 {
        self.0.get()
    }

    #[inline]
    fn of(count: u64) -> Option<Self> {
        NonZeroU64::new(count.min(MAX_MULTIPLICITY)).map(StackCount)
    }
}

/// A layout's bitset of slots whose multiplicity is greater than 1 ([`Layout::StackedMask`]).
pub trait StackedSet<S: SlotId>: Copy + Default + Debug + Eq + Hash + Send + Sync {
    /// Whether no slot in the state is stacked.
    fn is_empty(&self) -> bool;

    /// Whether any slot in `bits` is stacked.
    fn intersects(&self, bits: Bitboard<S>) -> bool;

    /// Whether `slot` is stacked.
    fn contains(&self, slot: S) -> bool;

    /// Marks `slot` as having multiplicity greater than 1.
    fn insert(&mut self, slot: S);

    /// Marks `slot` as having multiplicity 1.
    fn remove(&mut self, slot: S);

    /// The set of stacked slots as a bitboard.
    fn as_bitboard(&self) -> Bitboard<S>;

    /// Builds a stacked set from a bitboard, or `None` if non-empty in a layout without stacks.
    fn from_bitboard(bits: Bitboard<S>) -> Option<Self>;
}

/// [`Small`]'s stacked mask: always empty, occupying zero bytes.
impl<S: SlotId> StackedSet<S> for () {
    #[inline]
    fn is_empty(&self) -> bool {
        true
    }

    #[inline]
    fn intersects(&self, _bits: Bitboard<S>) -> bool {
        false
    }

    #[inline]
    fn contains(&self, _slot: S) -> bool {
        false
    }

    #[inline]
    fn insert(&mut self, _slot: S) {}

    #[inline]
    fn remove(&mut self, _slot: S) {}

    #[inline]
    fn as_bitboard(&self) -> Bitboard<S> {
        Bitboard::EMPTY
    }

    #[inline]
    fn from_bitboard(bits: Bitboard<S>) -> Option<Self> {
        bits.is_empty().then_some(())
    }
}

/// [`crate::Large`]'s stacked mask: a bitboard over all large slots.
impl StackedSet<LargeSlot> for Bitboard<LargeSlot> {
    #[inline]
    fn is_empty(&self) -> bool {
        Bitboard::is_empty(*self)
    }

    #[inline]
    fn intersects(&self, bits: Bitboard<LargeSlot>) -> bool {
        !(*self & bits).is_empty()
    }

    #[inline]
    fn contains(&self, slot: LargeSlot) -> bool {
        Bitboard::contains(*self, slot)
    }

    #[inline]
    fn insert(&mut self, slot: LargeSlot) {
        Bitboard::insert(self, slot);
    }

    #[inline]
    fn remove(&mut self, slot: LargeSlot) {
        Bitboard::remove(self, slot);
    }

    #[inline]
    fn as_bitboard(&self) -> Bitboard<LargeSlot> {
        *self
    }

    #[inline]
    fn from_bitboard(bits: Bitboard<LargeSlot>) -> Option<Self> {
        Some(bits)
    }
}

/// A layout's storage for batched identical triggers or stack entries ([`Layout::Batch`]).
pub trait TriggerBatch: Copy + Default + Debug + Eq + Hash + Send + Sync {
    /// Whether this layout can store a batch count greater than 1 or a per-member flag.
    const SUPPORTED: bool;
    /// An unbatched trigger or stack entry (`count == 1`, `per_member == false`).
    const ONE: Self;

    /// How many identical instances this batch represents (at least 1).
    fn count(self) -> u64;

    /// Whether each member of a stacked source triggers independently.
    fn per_member(self) -> bool;

    /// Builds a batch record, clamping `count` to [`MAX_MULTIPLICITY`] in layouts that support
    /// batching. Returns `None` if `count == 0` or if batching is unsupported.
    fn of(count: u64, per_member: bool) -> Option<Self>;

    /// Whether this entry carries non-default batch information.
    #[inline]
    fn is_batched(self) -> bool {
        self.count() > 1 || self.per_member()
    }

    /// Hashes the batch only when `count > 1` or `per_member`, keeping unbatched hashes intact.
    #[inline]
    fn hash_if_batched<H: Hasher>(self, h: &mut H) {
        if Self::SUPPORTED && self.is_batched() {
            self.hash(h);
        }
    }
}

/// [`Small`]'s batch record: always 1 and not per-member, occupying zero bytes.
impl TriggerBatch for () {
    const SUPPORTED: bool = false;
    const ONE: Self = ();

    #[inline]
    fn count(self) -> u64 {
        1
    }

    #[inline]
    fn per_member(self) -> bool {
        false
    }

    #[inline]
    fn of(count: u64, per_member: bool) -> Option<Self> {
        (count == 1 && !per_member).then_some(())
    }
}

/// [`crate::Large`]'s batch record: a non-zero count capped at [`MAX_MULTIPLICITY`] and
/// whether the trigger fires per member of a stacked source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Batch {
    pub count: NonZeroU64,
    pub per_member: bool,
}

impl Default for Batch {
    #[inline]
    fn default() -> Self {
        Self::ONE
    }
}

impl TriggerBatch for Batch {
    const SUPPORTED: bool = true;
    const ONE: Self = Batch {
        count: NonZeroU64::MIN,
        per_member: false,
    };

    #[inline]
    fn count(self) -> u64 {
        self.count.get()
    }

    #[inline]
    fn per_member(self) -> bool {
        self.per_member
    }

    #[inline]
    fn of(count: u64, per_member: bool) -> Option<Self> {
        NonZeroU64::new(count.min(MAX_MULTIPLICITY)).map(|count| Batch { count, per_member })
    }
}

const _: () = {
    assert!(size_of::<<Small as Layout>::Multiplicity>() == 0);
    assert!(size_of::<<Small as Layout>::StackedMask>() == 0);
    assert!(size_of::<<Small as Layout>::Batch>() == 0);
};

impl<L: Layout> State<L> {
    /// Whether any slot in this state represents more than one identical token.
    #[inline]
    pub fn has_stacks(&self) -> bool {
        !self.stacked.is_empty()
    }

    /// How many identical tokens the object in `slot` represents (1 for any ordinary object).
    #[inline]
    pub fn multiplicity(&self, slot: L::Slot) -> u64 {
        self.object(slot).multiplicity.get()
    }

    /// Total number of objects represented by `slots`, counting each stacked token by its
    /// multiplicity and capping the saturating sum at [`MAX_MULTIPLICITY`].
    #[inline]
    pub fn count_objects(&self, slots: Bitboard<L::Slot>) -> u64 {
        if !L::Multiplicity::SUPPORTED || !self.stacked.intersects(slots) {
            return u64::from(slots.count());
        }
        slots.iter().fold(0u64, |acc, s| {
            acc.saturating_add(self.multiplicity(s))
                .min(MAX_MULTIPLICITY)
        })
    }

    /// Saturating sum of `f(slot) * multiplicity(slot)` over every slot in `slots`.
    #[inline]
    pub fn sum_objects(&self, slots: Bitboard<L::Slot>, f: impl Fn(L::Slot) -> u64) -> u64 {
        if !L::Multiplicity::SUPPORTED || !self.stacked.intersects(slots) {
            return slots.iter().fold(0u64, |acc, s| acc.saturating_add(f(s)));
        }
        slots.iter().fold(0u64, |acc, s| {
            acc.saturating_add(f(s).saturating_mul(self.multiplicity(s)))
        })
    }

    /// Creates a token stack of `count` identical tokens in `slot` (still in [`Zone::Nowhere`],
    /// ready to be moved to the battlefield with [`State::move_object`]).
    ///
    /// Returns [`Full`] if `count == 0`, if `count > 1` in [`Small`], or if [`State::make_token`]
    /// fails.
    pub fn make_token_stack(
        &mut self,
        t: &GameTable,
        slot: L::Slot,
        owner: Seat,
        what: Copiable<L>,
        count: u64,
    ) -> Result<(), Full> {
        let mult = L::Multiplicity::of(count).ok_or(Full::here())?;
        self.make_token(t, slot, owner, what)?;
        self.object_mut(slot).multiplicity = mult;
        if mult.get() > 1 {
            self.stacked.insert(slot);
        }
        Ok(())
    }

    /// Resets `slot`'s stack multiplicity to 1 and removes it from [`State::stacked`]
    /// when moving to a zone other than the battlefield.
    #[inline]
    pub(crate) fn clear_stack_if_off_battlefield(&mut self, slot: L::Slot, to: Zone) {
        if L::Multiplicity::SUPPORTED && to != Zone::Battlefield {
            self.object_mut(slot).multiplicity = L::Multiplicity::ONE;
            self.stacked.remove(slot);
        }
    }

    /// Splits `take` tokens off the stacked battlefield token in `slot` into a newly allocated
    /// pool slot, copying all object fields, derived characteristics, knowledge, trackers,
    /// memos, counter rows, locked-in effect sets (see CR 611.2c), and object continuous
    /// effects (including copy effects) onto the new slot.
    ///
    /// # Panics
    ///
    /// Panics if `take < 1` or `take >= self.multiplicity(slot)`, or if `slot` is not a
    /// battlefield token.
    pub fn split_token_stack(&mut self, slot: L::Slot, take: u64) -> Result<L::Slot, Full> {
        let current = self.multiplicity(slot);
        assert!(
            take >= 1 && take < current,
            "split_token_stack requires 1 <= take ({take}) < multiplicity ({current})"
        );
        debug_assert!(self.object(slot).on_battlefield() && self.object(slot).is_token());

        let new_slot = L::Slot::pool()
            .find(|&s| self.object(s).zone == Zone::Nowhere)
            .ok_or(Full::here())?;
        let new_incarnation = self
            .object(new_slot)
            .incarnation
            .checked_add(1)
            .ok_or(Full::here())?;

        let remain = current - take;
        let remain_mult = L::Multiplicity::of(remain).ok_or(Full::here())?;
        let take_mult = L::Multiplicity::of(take).ok_or(Full::here())?;

        let old_bf_idx = self
            .battlefield_position(slot)
            .expect("stacked token on battlefield");
        let derived = self.derived[old_bf_idx];

        let mut cloned: Object<L> = self.object(slot).clone();
        cloned.incarnation = new_incarnation;
        cloned.multiplicity = take_mult;
        cloned.battlefield_index = L::OFF_BATTLEFIELD;

        self.object_mut(slot).multiplicity = remain_mult;
        if remain == 1 {
            self.stacked.remove(slot);
        }

        *self.object_mut(new_slot) = cloned;
        if take > 1 {
            self.stacked.insert(new_slot);
        }

        let owner_idx = self.object(new_slot).pile_seat().index();
        self.zones.members[owner_idx][Zone::Battlefield.index()].insert(new_slot);
        self.enter_battlefield(new_slot)?;
        let new_bf_idx = self.battlefield.len() - 1;
        self.derived[new_bf_idx] = derived;

        for known in self.knowledge.as_mut_slice() {
            if known.contains(slot) {
                known.insert(new_slot);
            }
        }

        self.trackers.clone_slot(slot, new_slot);

        if self.keyed.contains(slot) {
            let mut any_keyed = false;
            let memo_len = self.memos.entries.len();
            for i in 0..memo_len {
                let entry = self.memos.entries.as_slice()[i];
                if entry.slot == slot {
                    self.memos.entries.push(Remembered {
                        slot: new_slot,
                        memo: entry.memo,
                    })?;
                    any_keyed = true;
                }
            }
            any_keyed |= self.counters.clone_slot(slot, new_slot)?;
            any_keyed |= self.effects.clone_slot(slot, new_slot, new_incarnation)?;
            if any_keyed {
                self.keyed.insert(new_slot);
            }
        }

        Ok(new_slot)
    }

    /// Merges un-named, face-up battlefield token slots with identical [`State::signature`] and
    /// timestamp by summing their multiplicities (capped at [`MAX_MULTIPLICITY`]) and
    /// reclaiming the duplicate slots via [`State::cease_to_exist`] without firing zone-leave
    /// events.
    pub fn coalesce_token_stacks(&mut self) {
        if !L::Multiplicity::SUPPORTED || self.flags.derived_dirty {
            return;
        }
        let mut excluded = self.named();
        for row in self.grant_rows() {
            if let Some(lender) = row.lender() {
                excluded.insert(lender);
            }
        }
        let mut eligible: Vec<L::Slot> = Vec::new();
        for &slot in self.battlefield.iter() {
            let o = self.object(slot);
            if o.is_token()
                && o.face != FaceIx::DOWN
                && o.attached_to.is_none()
                && !excluded.contains(slot)
            {
                eligible.push(slot);
            }
        }
        if eligible.len() < 2 {
            return;
        }

        // Phase 1: identify (keep, dup) pairs while derived characteristics are intact.
        let mut merges: Vec<(L::Slot, L::Slot)> = Vec::new();
        let mut keepers: Vec<L::Slot> = Vec::new();
        for &slot in &eligible {
            let ts = self.object(slot).timestamp;
            let sig = self.signature(slot);
            let matched = keepers
                .iter()
                .copied()
                .find(|&k| self.object(k).timestamp == ts && self.signature(k) == sig);
            if let Some(keep) = matched {
                if self.object(slot).incarnation < u16::MAX {
                    merges.push((keep, slot));
                }
            } else {
                keepers.push(slot);
            }
        }

        // Phase 2: apply merges and reclaim duplicate slots, keeping `derived` aligned.
        for (keep, dup) in merges {
            let sum = self
                .multiplicity(keep)
                .saturating_add(self.multiplicity(dup))
                .min(MAX_MULTIPLICITY);
            self.object_mut(keep).multiplicity =
                L::Multiplicity::of(sum).expect("merged stack multiplicity >= 2");
            if sum > 1 {
                self.stacked.insert(keep);
            }
            let bf_idx = self.battlefield_position(dup);
            let bf_len = self.battlefield.len();
            self.cease_to_exist(dup)
                .expect("duplicate token incarnation checked below u16::MAX");
            if let Some(i) = bf_idx {
                self.derived.as_mut_slice().copy_within((i + 1)..bf_len, i);
            }
            self.flags.derived_dirty = false;
        }
    }
}

#[cfg(test)]
mod tests;
