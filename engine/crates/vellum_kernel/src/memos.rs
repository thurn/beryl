//! The Memos store: what an object remembers of how it was cast or entered.
//!
//! A memo is written once, with [`State::remember`], and read by the object's own abilities
//! through a query by kind: [`State::paid`], [`State::x_of`]. It ends with its object,
//! inside the zone move
//! (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007): "An object that moves
//! from one zone to another becomes a new object with no memory of, or relation to, its
//! previous existence."), so an entry names a slot and is always about the object now in
//! it. A kind with nothing live costs its reader one AND.
//!
//! Built so far: what a permanent remembers of the spell it was, the costs paid for it and
//! the value of X; what exiled a card, a memo of the exiled card naming what exiled it,
//! which ends with the card as every memo does ([`Memo::ExiledWith`] and
//! [`Memo::ExiledUntil`] name one object by its slot and incarnation, a [`Link`]); and the
//! value a permanent chose as it entered ([`Memo::Chosen`]).
//!
//! A memo that names another object names it by a [`Link`] wherever that object can leave
//! its zone while the memo lasts, so that a new object in the same slot is never taken for
//! it. The kernel contract ("Object references") says why each memo that names a bare slot
//! cannot outlive the object in it.
//!
//! Implements: none. Stores facts about objects for their abilities to read later.

use vellum_card::{CastingKind, CastingKinds};

use crate::bitboard::Bitboard;
use crate::fit::{Misfit, room};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::invariants::{At, Violation, check};
use crate::layout::{Layout, Number, Queue, Small};
use crate::observation::Observation;
use crate::reference::{CardIn, Exile};
use crate::relayout::{Relayout, queue, slot};
use crate::state::{State, Zone};
use crate::store::{Duration, Ended, Store};
use crate::table::GameTable;

mod combat;
mod control;
mod designation;
mod face_down;
mod graveyard_cast;
mod kinds;
mod link;
mod marks;
mod memo;
mod paired;
mod piles;
mod preparation;
mod spell;

use kinds::Kinds;
pub use link::{Link, LinkKind};
pub use marks::ObjectMarks;
pub use memo::Memo;

/// The memos a [`Small`] game holds at once. One past it stalls the game into
/// [`crate::Large`], whose store grows.
pub const MEMOS: usize = 32;

/// An entry: a memo of the object now in a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Remembered<L: Layout = Small> {
    pub(crate) slot: L::Slot,
    pub(crate) memo: Memo<L>,
}

/// An entry is 4 bytes in [`Small`] and the store 136, the most the state's room (the
/// crate's contract, "Stores") allows for each, since [`Memo::ExiledWith`] holds an
/// incarnation byte beside a slot.
const _: () = assert!(size_of::<Remembered<Small>>() <= 4 && size_of::<Memos<Small>>() <= 136);

impl<L: Layout> Default for Remembered<L> {
    fn default() -> Self {
        Remembered {
            slot: L::Slot::default(),
            memo: Memo::X(L::Count::ZERO),
        }
    }
}

/// The Memos store: the entries in the order they were written, and the kinds among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Memos<L: Layout = Small> {
    pub(crate) entries: L::Queue<Remembered<L>, MEMOS>,
    kinds: Kinds,
}

impl Copy for Memos<Small> {}

/// The entries alone: the kinds are an index of them, and a hash of a state is a hash of
/// the game.
impl<L: Layout> std::hash::Hash for Memos<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.entries.hash(h);
    }
}

impl<L: Layout> Memos<L> {
    /// The entries, if one of them has a memo of a kind in `kinds`; none otherwise.
    #[inline]
    fn of(&self, kinds: u32) -> &[Remembered<L>] {
        if self.kinds.0 & kinds == 0 {
            return &[];
        }
        self.entries.as_slice()
    }

    /// Ends the entries `keep` refuses and says what that changed.
    #[inline]
    fn end(&mut self, keep: impl Fn(&Remembered<L>) -> bool) -> Ended {
        let mut done = Ended::default();
        let mut kinds = 0;
        self.entries.retain(|e| {
            let kept = keep(e);
            if kept {
                kinds |= e.memo.kinds();
            } else {
                done.any = true;
                done.layer_input |= e.memo.layer_input();
            }
            kept
        });
        self.kinds = Kinds(kinds);
        done
    }

    /// What `read` makes of the first memo of the object in `slot` it accepts, if a memo of a
    /// kind in `kinds` is live.
    #[inline]
    fn find<T>(&self, kinds: u32, slot: L::Slot, read: impl Fn(Memo<L>) -> Option<T>) -> Option<T> {
        self.of(kinds)
            .iter()
            .filter(|e| e.slot == slot)
            .find_map(|e| read(e.memo))
    }

    /// Whether the object in `slot` remembers exactly `memo`, a memo of a kind in `kinds`.
    #[inline]
    fn has(&self, kinds: u32, slot: L::Slot, memo: Memo<L>) -> bool {
        (self.of(kinds).iter()).any(|e| e.slot == slot && e.memo == memo)
    }

    /// The objects that remember exactly `memo`, if a memo of a kind in `kinds` is live.
    #[inline]
    fn remembering(&self, kinds: u32, memo: Memo<L>) -> Bitboard<L::Slot> {
        self.of(kinds)
            .iter()
            .filter(|e| e.memo == memo)
            .map(|e| e.slot)
            .collect()
    }
}

impl<L: Layout> Store<L> for Memos<L> {
    fn empty() -> Self {
        Memos {
            entries: Default::default(),
            kinds: Kinds::default(),
        }
    }

    fn keys(&self) -> Bitboard<L::Slot> {
        self.entries.iter().map(|e| e.slot).collect()
    }

    /// What exiled each card that remembers it. With no such card in the game, one AND.
    #[inline]
    fn names(&self) -> Bitboard<L::Slot> {
        self.of(Kinds::NAMING)
            .iter()
            .filter_map(|e| e.memo.names())
            .collect()
    }

    fn forget(&mut self, slot: L::Slot) -> Ended {
        self.end(|e| e.slot != slot)
    }

    /// Convoke and drawn memos last until cleanup ([`Duration::EndOfTurn`]), and so does a
    /// permanent's saddled status ([`ObjectMarks::SADDLED`]); every other memo lasts as long
    /// as its object and no longer.
    #[inline]
    fn expire(&mut self, ended: Duration) -> Ended {
        if ended != Duration::EndOfTurn {
            return Ended::default();
        }
        let mut done = Ended::default();
        if self.kinds.0 & Kinds::SOLVED != 0 {
            done = self.unsaddle();
        }
        if self.kinds.0 & (Kinds::CONVOKED | Kinds::DRAWN) != 0 {
            done = done.and(self.end(|e| !matches!(e.memo, Memo::Convoked(_) | Memo::Drawn)));
        }
        done
    }


    fn fits<M: Layout>(&self) -> Result<(), Misfit> {
        self.combat_fits::<M>()?;
        for e in self.entries.iter() {
            if let Memo::X(x) = e.memo {
                crate::fit::fits_number::<M::Count>("remembered X", x.to_i64())?;
            }
        }
        room(
            "the memos",
            self.entries.len(),
            <M::Queue<Remembered<M>, MEMOS> as Queue<_>>::CAPACITY,
        )
    }

    fn check(&self, s: &State<L>, _: &GameTable) -> Result<(), Violation> {
        let mut kinds = 0;
        for (i, e) in self.entries.iter().enumerate() {
            kinds |= e.memo.kinds();
            let at = Some(At::Slot(e.slot.index()));
            let zone = |slot: L::Slot| s.object(slot).zone;
            check(
                e.memo.held_in(zone(e.slot)),
                "a memo on an object in no zone to remember it",
                at,
            )?;
            check(
                e.memo.holds(zone),
                "a memo of nothing, or of what exiled it and has gone",
                at,
            )?;
            check(
                e.memo.names().is_none() || e.memo.kinds() & Kinds::NAMING != 0,
                "a memo names a slot and its kind is not among those that do",
                at,
            )?;
            let again = |earlier: &Remembered<L>| {
                earlier.slot == e.slot && earlier.memo.same_variant(e.memo)
            };
            check(
                !self.entries.as_slice()[..i].iter().any(again),
                "an object remembers one thing twice",
                at,
            )?;
        }
        check(
            kinds == self.kinds.0,
            "the kinds of memo disagree with the memos",
            None,
        )
    }

    /// Nothing: a checkpoint of the board keeps the memos read after the turn they were
    /// written, the cost a permanent's static abilities ask about and what exiled a card,
    /// with the permanent and the card. The rest are read by a permanent's enters
    /// abilities alone, which have left the stack by then.
    fn lingering(&self, _: &State<L>, _: &GameTable) -> Option<String> {
        None
    }
}

impl<L: Layout> Relayout for Memos<L> {
    type In<M: Layout> = Memos<M>;

    fn relayout<M: Layout>(&self) -> Memos<M> {
        Memos {
            entries: queue(self.entries.as_slice(), |e| Remembered {
                slot: slot(e.slot),
                memo: e.memo.relayout(),
            }),
            kinds: self.kinds,
        }
    }
}

/// What the Memos store holds about one object, to compare two objects by
/// ([`State::signature`]): equal when the two remember the same things, written in the
/// same order.
#[derive(Clone, Copy, Debug)]
pub struct MemosOf<'a, L: Layout = Small> {
    /// The store's entries, or none where no store has an entry about the object.
    entries: &'a [Remembered<L>],
    slot: L::Slot,
    /// The state, for which object is now in a slot a memo names.
    state: &'a State<L>,
}

impl<L: Layout> MemosOf<'_, L> {
    /// The object's memos, in the order they were written.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = Memo<L>> + '_ {
        let slot = self.slot;
        self.entries
            .iter()
            .filter(move |e| e.slot == slot)
            .map(|e| e.memo)
    }

    /// Whether the object remembers a cost of this kind paid for its spell.
    #[inline]
    pub fn paid(&self, kind: CastingKind) -> bool {
        self.iter()
            .any(|memo| matches!(memo, Memo::Paid(paid) if paid.contains(kind)))
    }

    /// The slot of the object whose ability exiled this card, among the cards "exiled
    /// with" it (see CR 607.2a), if that object is the one in the slot now: a card exiled
    /// with an object that has since left its zone is exiled with nothing on the board.
    #[inline]
    pub fn exiled_with(&self) -> Option<L::Slot> {
        self.iter().find_map(|memo| {
            let Memo::ExiledWith(link) = memo else {
                return None;
            };
            link.is(self.state.object_ref(link.slot))
                .then_some(link.slot)
        })
    }

    /// The slot of the permanent this card is exiled until the leaving of (see CR 610.3), if
    /// that permanent is the object in the slot now ([`Link`]).
    #[inline]
    pub fn exiled_until(&self) -> Option<L::Slot> {
        self.iter().find_map(|memo| {
            let Memo::ExiledUntil(link) = memo else {
                return None;
            };
            link.is(self.state.object_ref(link.slot))
                .then_some(link.slot)
        })
    }
}

impl<L: Layout> PartialEq for MemosOf<'_, L> {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl<L: Layout> Eq for MemosOf<'_, L> {}

impl<L: Layout> State<L> {
    /// Has the object in `slot` keep `memo` until it leaves its zone (see
    /// [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)). Each [`Memo`] defines
    /// duplicates. The layer results are stale if the layers read the memo.
    #[inline]
    pub fn remember(&mut self, slot: L::Slot, memo: Memo<L>) -> Result<(), Full> {
        debug_assert!(memo.held_in(self.object(slot).zone));
        debug_assert!(!self.memos(slot).iter().any(|m| m.same_variant(memo)));
        self.memos.entries.push(Remembered { slot, memo })?;
        self.memos.kinds.0 |= memo.kinds();
        self.keyed.insert(slot);
        if memo.layer_input() || (matches!(memo, Memo::ExiledWith(_)) && self.layers_read_linked())
        {
            self.flags.derived_dirty = true;
        }
        Ok(())
    }

    /// Whether the spell that became the permanent in `slot` was cast with a cost of this
    /// kind paid (see [CR 702.33d](https://yawgatog.com/resources/magic-rules/#R70233d)). With
    /// no permanent in the game that remembers one of the kind, one AND.
    #[inline]
    pub fn paid(&self, slot: L::Slot, kind: CastingKind) -> bool {
        let asked = CastingKinds::NONE.with(kind);
        self.memos
            .of(Kinds::paid(asked))
            .iter()
            .any(|e| e.slot == slot && matches!(e.memo, Memo::Paid(paid) if paid.contains(kind)))
    }

    /// Reveals face-down components under the face-up tops of merged permanents
    /// (see [CR 708.9]): "At the end of each game, all ... face-down components of
    /// merged permanents ... must be revealed to all players."
    ///
    /// [CR 708.9]: https://yawgatog.com/resources/magic-rules/#R7089
    pub fn reveal_face_down_components(&mut self) {
        if self.memos.kinds.0 & Kinds::FACE_DOWN_UNDER == 0 {
            return;
        }
        let players = self.players();
        for row in self.memos.entries.as_mut_slice() {
            if let Memo::FaceDownUnder(knew) = &mut row.memo {
                *knew = players;
            }
        }
    }

    /// Whether the permanent in `slot` was a spell its controller cast
    /// ([`Memo::Cast`]). With no permanent in the game that remembers one, one AND.
    #[inline]
    pub fn was_cast(&self, slot: L::Slot) -> bool {
        self.memos.has(Kinds::CAST, slot, Memo::Cast)
    }

    /// The value of X the permanent in `slot` was cast with
    /// (see [CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)), 0 if none. With
    /// no permanent in the game that remembers one, one AND.
    #[inline]
    pub fn x_of(&self, slot: L::Slot) -> L::Count {
        let x = |memo| if let Memo::X(x) = memo { Some(x) } else { None };
        self.memos.find(Kinds::X, slot, x).unwrap_or(L::Count::ZERO)
    }

    /// The number of creatures the permanent in `slot` devoured as it entered
    /// ([`Memo::Devoured`], see CR 702.82b), 0 if none.
    #[inline]
    pub fn devoured_of(&self, slot: L::Slot) -> L::Count {
        let devoured = |memo| {
            if let Memo::Devoured(n) = memo {
                Some(n)
            } else {
                None
            }
        };
        self.memos
            .find(Kinds::X, slot, devoured)
            .unwrap_or(L::Count::ZERO)
    }

    /// The card the permanent in `slot` really is while a copy effect gives it the values of
    /// another ([`Memo::Really`]), if one does. With no such permanent in the game, one AND.
    #[inline]
    pub fn really(&self, slot: L::Slot) -> Option<L::Card> {
        let really = |memo| {
            if let Memo::Really(card) = memo {
                Some(card)
            } else {
                None
            }
        };
        self.memos.find(Kinds::REALLY, slot, really)
    }

    /// Whether `player` knows the card the object in `slot` really is
    /// ([`State::card_really_is`]): for a merged permanent over a face-down component, the
    /// players who knew that card ([`Memo::FaceDownUnder`]); for any other object, whoever
    /// knows the object ([`State::knows`]). With no such permanent in the game, one AND.
    #[inline]
    pub fn knows_card_really_is(&self, player: Seat, slot: L::Slot) -> bool {
        let knew = |memo| {
            if let Memo::FaceDownUnder(knew) = memo {
                Some(knew)
            } else {
                None
            }
        };
        (self.memos.find(Kinds::FACE_DOWN_UNDER, slot, knew))
            .map_or_else(|| self.knows(player, slot), |knew| knew.contains(player))
    }

    /// Makes the card the permanent in `slot` really is `card` ([`Memo::Really`]), in a
    /// position dealt for a player who does not know it ([`Observation`]).
    pub(crate) fn deal_card_really_is(&mut self, slot: L::Slot, card: L::Card) {
        for e in self.memos.entries.as_mut_slice() {
            if e.slot == slot && matches!(e.memo, Memo::Really(_)) {
                e.memo = Memo::Really(card);
            }
        }
    }

    /// The cards exiled until the permanent in `source` leaves the battlefield
    /// (see [CR 610.3](https://yawgatog.com/resources/magic-rules/#R6103)): those exiled until
    /// the object in the slot now, never an earlier one ([`Link`]). With no card in the game
    /// exiled this way, one AND.
    #[inline]
    pub fn exiled_until(&self, source: L::Slot) -> Bitboard<L::Slot> {
        if self.memos.kinds.0 & Kinds::EXILED_UNTIL == 0 {
            return Bitboard::EMPTY;
        }
        let until = Memo::ExiledUntil(Link::to(self.object_ref(source)));
        self.memos.remembering(Kinds::EXILED_UNTIL, until)
    }

    /// Ends `card`'s memo of what it was exiled until, if it has one: the card
    /// stays in exile as that permanent leaves, as an Aura with nothing it could enchant does
    /// (see [CR 303.4g](https://yawgatog.com/resources/magic-rules/#R3034g)): "If an Aura is
    /// entering the battlefield and there is no legal object or player for it to enchant, the
    /// Aura remains in its current zone". It is exiled until nothing any more.
    #[cold]
    #[inline(never)]
    pub fn end_exiled_until(&mut self, card: CardIn<Exile, L>) {
        let slot = card.slot();
        let done = self
            .memos
            .end(|e| !(e.slot == slot && matches!(e.memo, Memo::ExiledUntil(_))));
        self.settle_ended(done);
    }

    /// The player under whose control the phased-out permanent in `slot` phased out, if it is not
    /// its base controller ([`Memo::PhasedOutUnder`]). With no permanent in the game that
    /// remembers one, one AND.
    #[inline]
    pub(crate) fn phased_out_under(&self, slot: L::Slot) -> Option<Seat> {
        let under = |memo| {
            if let Memo::PhasedOutUnder(p) = memo {
                Some(p)
            } else {
                None
            }
        };
        self.memos.find(Kinds::PHASED_OUT_UNDER, slot, under)
    }

    /// Ends the [`Memo::PhasedOutUnder`] of the permanents in `slots` as they phase in.
    pub(crate) fn forget_phased_out_under(&mut self, slots: Bitboard<L::Slot>) {
        if self.memos.kinds.0 & Kinds::PHASED_OUT_UNDER != 0 {
            let done = self
                .memos
                .end(|e| !(matches!(e.memo, Memo::PhasedOutUnder(_)) && slots.contains(e.slot)));
            self.settle_ended(done);
        }
    }

    /// Has the card in `slot`, just drawn into its owner's hand, remember that it was drawn
    /// this turn ([`Memo::Drawn`]).
    ///
    /// # Errors
    ///
    /// If the memo store has no room.
    #[cold]
    #[inline(never)]
    pub fn remember_drawn(&mut self, slot: L::Slot) -> Result<(), Full> {
        self.remember(slot, Memo::Drawn)
    }

    /// The cards in `player`'s hand drawn this turn ([`Memo::Drawn`]). With no such card in
    /// the game, one AND.
    #[inline]
    pub fn drawn_this_turn(&self, player: Seat) -> Bitboard<L::Slot> {
        if self.memos.kinds.0 & Kinds::DRAWN == 0 {
            return Bitboard::EMPTY;
        }
        self.memos.remembering(Kinds::DRAWN, Memo::Drawn)
            & self.zone(crate::state::ZoneKey::Of(player, Zone::Hand))
    }

    /// Everything the object in `slot` remembers: for [`State::signature`], tools, tests
    /// and a view. The rules ask by kind. With nothing stored about the object, one bit
    /// test.
    #[inline]
    pub fn memos(&self, slot: L::Slot) -> MemosOf<'_, L> {
        MemosOf {
            entries: if self.keyed.contains(slot) {
                self.memos.entries.as_slice()
            } else {
                &[]
            },
            slot,
            state: self,
        }
    }
}

impl<'a, L: Layout> Observation<'a, L> {
    /// Everything the object in `slot` remembers. A memo is as public as its object: how a
    /// spell was cast is announced
    /// (see [CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b)), and the permanent
    /// it became is on the battlefield for every player to see.
    pub fn memos(&self, slot: L::Slot) -> MemosOf<'a, L> {
        self.shown().memos(slot)
    }
}

mod chosen;

#[cfg(test)]
mod tests;
