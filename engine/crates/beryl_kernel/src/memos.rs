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

use beryl_card::{CastingKind, CastingKinds, ManaColor, ModePicks};

use crate::bitboard::Bitboard;
use crate::chosen::ChosenValue;
use crate::fit::{Misfit, room};
use crate::fixed::Full;
use crate::ids::{Seat, SlotId};
use crate::invariants::{At, Violation, check};
use crate::layout::{Layout, Number, Queue, Small};
use crate::observation::Observation;
use crate::player_set::PlayerSet;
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
mod link;
mod piles;
mod preparation;
mod spell;
mod value;

pub use link::{Link, LinkKind};

/// The memos a [`Small`] game holds at once. One past it stalls the game into
/// [`crate::Large`], whose store grows.
pub const MEMOS: usize = 32;

/// One thing an object remembers. A new kind is a variant here, its arm in each of the
/// methods below and its reader: the store's own code names no kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Memo<L: Layout = Small> {
    /// The permanent's spell was cast with these kinds of cost paid, a kicker cost among
    /// them or an evoke cost
    /// (see [CR 702.33d](https://yawgatog.com/resources/magic-rules/#R70233d): "If a spell's
    /// controller declares the intention to pay any of that spell's kicker costs, that
    /// spell has been 'kicked.'"). Never the empty set: a permanent whose spell paid none
    /// remembers nothing.
    Paid(CastingKinds),
    /// The value of X the permanent's spell was cast with, for its enters abilities
    /// (see [CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)): "the value of X
    /// for that ability is the same as the value of X for that spell". Never 0, which is
    /// what a permanent with no such memo answers.
    X(L::Count),
    /// The card in exile was exiled by an ability of the object in this slot, whose linked
    /// ability refers to the cards "exiled with" it
    /// (see [CR 607.2a](https://yawgatog.com/resources/magic-rules/#R6072a)): "If an object has
    /// an activated or triggered ability printed on it that instructs a player to exile one
    /// or more cards and an ability printed on it that refers either to 'the exiled cards'
    /// or to cards 'exiled with [this object],' these abilities are linked."
    ///
    /// It names one object, by its slot and incarnation ([`Link`]): the card stays exiled with
    /// that object after the object has left its zone or ceased to exist, for an ability of
    /// it still on the stack, and is never exiled with a new object in the same slot.
    ExiledWith(Link<L>),
    /// The card in exile was exiled until this permanent leaves the battlefield, which
    /// returns it
    /// (see [CR 610.3](https://yawgatog.com/resources/magic-rules/#R6103)): "Some one-shot
    /// effects cause an object to change zones 'until' a specified event occurs."
    ///
    /// It names one object, by its slot and incarnation ([`Link`]): a new permanent in the
    /// same slot (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)) is never
    /// the one the card waits for, even if the card was not returned as the old one left.
    ExiledUntil(Link<L>),
    /// The value the permanent chose as it entered: a color, a creature type or a card name
    /// (see [CR 614.12a](https://yawgatog.com/resources/magic-rules/#R61412a)): "If a replacement
    /// effect that modifies how a permanent enters the battlefield requires a choice, that
    /// choice is made before the permanent enters the battlefield." Not a copiable value
    /// (see [CR 707.2](https://yawgatog.com/resources/magic-rules/#R7072)): "Other effects
    /// (including type-changing and text-changing effects), status, counters, and stickers
    /// are not copied." A copy of the permanent makes its own choice as it enters, and a
    /// permanent that becomes a copy keeps this one.
    Chosen(ChosenValue<L>),
    /// The card the permanent really is, at this game index, while a copy effect gives it the
    /// values of another ([`crate::effects::copy`]): its definition field names the one it
    /// copies, so that every reader of its values reads them as it would of any object, and
    /// this is what it is again once it leaves the battlefield (see [CR 707.2]): "When copying an
    /// object, the copy acquires the copiable values of the original object's characteristics".
    /// A token has none: a token copy is what it copied wherever it is (see CR 111.3).
    ///
    /// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
    Really(L::Card),
    /// The permanent was put onto the battlefield by an ability of this object, whose other
    /// abilities refer to it: an Aura's "enchant creature put onto the battlefield with this
    /// Aura", and its "that creature" once the Aura has left. It names one object, by its slot and
    /// incarnation ([`Link`]), as [`Memo::ExiledWith`] does: an ability of the Aura still on
    /// the stack after the Aura left finds the permanent, and a new object in the Aura's slot
    /// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)) never does.
    PutOntoBattlefieldWith(Link<L>),
    /// The phased-out permanent phased out under this player's control, who is not the player
    /// who put it onto the battlefield: it phases in during that player's untap step
    /// (see [CR 702.26a]): "all phased-out permanents that had phased out under that player's
    /// control “phase in.”" A permanent without it phased out under its base controller's
    /// control ([`crate::phasing`]).
    ///
    /// [CR 702.26a]: https://yawgatog.com/resources/magic-rules/#R70226a
    PhasedOutUnder(Seat),
    /// The card is one of the cards of the merged permanent in this slot, other than the
    /// card in the permanent's own slot (see [CR 731.2]): "That permanent becomes a merged
    /// permanent represented by the card or copy that represented that object in addition to
    /// any other components that were representing it." It waits in [`Zone::Merged`], in no
    /// battlefield list, and goes where the permanent goes as it leaves the battlefield
    /// ([`State::pile`]). Which card is on top is the permanent's copiable values' to say
    /// ([`crate::query::Copiable::merged_with`]).
    ///
    /// [CR 731.2]: https://yawgatog.com/resources/magic-rules/#R7312
    PartOf(L::Slot),
    /// The card the permanent really is ([`Memo::Really`]) was face down when a card merged
    /// over it, and stays a face-down component of the merged permanent, which only these
    /// players know (see [CR 731.2e]): "If a merged permanent contains face-up and face-down
    /// components, the permanent's status is determined by its topmost component." The
    /// merged permanent itself is face up and every player knows it, so its slot is known to
    /// all ([`State::knows`]); this says who knows the card behind it
    /// ([`State::knows_card_really_is`]). It is revealed as the permanent leaves the
    /// battlefield (see [CR 708.9]): "If a face-down permanent or a face-down component of a
    /// merged permanent moves from the battlefield to any other zone, its owner must reveal
    /// it to all players as they move it."
    ///
    /// [CR 731.2e]: https://yawgatog.com/resources/magic-rules/#R7312e
    /// [CR 708.9]: https://yawgatog.com/resources/magic-rules/#R7089
    FaceDownUnder(PlayerSet),
    /// The card was under the merged or melded permanent whose own card this is when that
    /// permanent was exiled, and the two went to exile together. It names that card in exile
    /// by its slot and incarnation ([`Link`]): once the card leaves exile, it and any later
    /// object in its slot are no longer part of the group, even if the card is exiled again. An effect that can
    /// find one of the cards the permanent became finds every one of them (see [CR 713.8c]):
    /// "If an effect can find the new object that a melded permanent becomes as it leaves the
    /// battlefield, it finds both cards." The same holds of a merged permanent (see
    /// [CR 731.3c]). Kept while the card stays in exile.
    ///
    /// [CR 713.8c]: https://yawgatog.com/resources/magic-rules/#R7138c
    /// [CR 731.3c]: https://yawgatog.com/resources/magic-rules/#R7313c
    ExiledFromPileOf(Link<L>),
    /// This permanent entered by resolving a face-down spell cast for morph (see CR 702.37c),
    /// or by resolving one an effect cast face down.
    Morphed,
    /// This face-down spell, or the permanent it became, was cast face down by an effect
    /// that turns the permanent face up as it is used, Illusionary Mask's: "If the creature
    /// that spell becomes as it resolves has not been turned face up and would assign or deal
    /// damage, be dealt damage, or become tapped, instead it's turned face up and assigns or
    /// deals damage, is dealt damage, or becomes tapped." A replacement effect of the
    /// permanent's own, which outlasts the effect that made it (`beryl_card`'s
    /// `CastFace::DownTurnedUpWhenUsed`). The spell remembers it on the stack, and the
    /// permanent as it enters.
    TurnsUpWhenUsed,
    /// This permanent was a spell that its controller cast, which became it as it resolved:
    /// what "if you cast it" asks ([`beryl_card::Condition::Cast`]). A copy of a spell was
    /// not cast (see [CR 707.10]): "a copy of a spell isn't cast". Kept only in a game with a
    /// card that asks ([`crate::Capability::RemembersCast`]).
    ///
    /// [CR 707.10]: https://yawgatog.com/resources/magic-rules/#R70710
    Cast,
    /// A Class level (see [CR 717.2b]): "A level is a designation that any permanent can
    /// have." The memo stays with the same object through copy and type changes.
    ///
    /// [CR 717.2b]: https://yawgatog.com/resources/magic-rules/#R7172b
    ClassLevel(u8),
    /// A solved designation (see [CR 720.3b]): "Once a permanent becomes solved, it stays
    /// solved until it leaves the battlefield."
    ///
    /// [CR 720.3b]: https://yawgatog.com/resources/magic-rules/#R7203b
    Solved,
    /// This attacker is in the band identified by the first member's slot number at
    /// declaration. The number still identifies the band if that creature leaves combat. A
    /// bare slot: the number is only compared between members' memos, never read as an
    /// object (the kernel contract, "Object references", says why).
    CombatBand(L::Slot),
    /// The prepared designation and the copy it created, while that copy remains in exile
    /// or is being cast (see CR 723.3a–c). Phasing out removes the copy but preserves the memo.
    /// A bare slot: every way the copy can leave exile, other than being cast, sets it to
    /// `None` first (the kernel contract, "Object references", says why).
    Prepared(Option<L::Slot>),
    /// This permanent used its permission to cast from a graveyard once each turn
    /// ([`beryl_card::Ability::cast_from_graveyard_each_turn`]) this turn. Each turn begins
    /// with none ([`State::forget_graveyard_casts`]); a permanent entering later is new.
    CastFromGraveyard,
    /// The controller the layer results last gave this permanent, where that is not its base
    /// controller: what the next results are compared with to find a permanent whose
    /// controller a static ability changed ([`State::note_control_changes`]). Kept only in a
    /// game with a card whose static ability changes control
    /// ([`crate::Capability::StaticControl`]).
    ControlledBy(Seat),
    /// This creature was tapped to convoke the spell named by the link, or the permanent that
    /// spell became as it resolved (see [CR 702.51a]). Written only in a game with a card
    /// that reads [`beryl_card::Objects::Convoked`] ([`crate::Capability::ReadsConvokers`]),
    /// re-pointed when the spell enters the battlefield, and removed when the spell leaves the
    /// stack any other way or at cleanup.
    ///
    /// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
    Convoked(Link<L>),
    /// The modes chosen for a spell on the stack (see CR 601.2b).
    Modes(ModePicks),
    /// The colors of mana spent to cast the spell on the stack, a bit per color in the order
    /// of `beryl_card`'s `ManaColor` (colorless has none), for its effect's
    /// `Amount::ColorsSpent`. Never 0. Written only in a game with a card that reads it
    /// ([`crate::Capability::ColorsSpent`]); a copy of the spell has none.
    ColorsSpent(u8),
    /// Total mana spent to cast the spell or permanent (`Amount::ManaSpent`, `Condition::SpentMana`).
    ManaSpent(L::Count),
    /// Per-color mana spent to cast the spell or permanent (`Condition::SpentMana`). Never 0.
    ColorSpent(ManaColor, L::Count),
    /// This card in a hand was drawn this turn: what "cards drawn this turn" reads
    /// (`beryl_card`'s `Objects::DrawnThisTurn`). Written as a card is drawn, only in a game
    /// with a card that reads it ([`crate::Capability::DrawnMemo`]), and ended at cleanup or
    /// as the card leaves the hand, after which it is a new object (see CR 400.7) that was
    /// never drawn. A card put into a hand any other way was not drawn (see [CR 121.1]): "A
    /// player draws a card by putting the top card of their library into their hand."
    ///
    /// [CR 121.1]: https://yawgatog.com/resources/magic-rules/#R1211
    Drawn,
    /// The card in its owner's hand has an ability on the stack whose cost returned a creature
    /// that was attacking this player, so the ability puts the card onto the battlefield
    /// attacking the same one, as ninjutsu does (see CR 702.49c). Written as the cost is paid,
    /// only in a game with [`crate::Capability::Ninjutsu`]; ends as the card leaves the hand.
    CostAttackedPlayer(Seat),
    /// As [`Memo::CostAttackedPlayer`], of a returned creature that was attacking this
    /// planeswalker. It names the planeswalker by a [`Link`], so a planeswalker that has left
    /// the battlefield since is attacked by nothing (see CR 508.4a).
    CostAttackedPlaneswalker(Link<L>),
}

/// The kinds of memo among a store's entries: its index by kind, so that a reader of a kind
/// with nothing live stops at one AND. One bit for the value of X, one for each kind of
/// cost the vocabulary's list has, one for each way a card remembers what exiled it, and one
/// for a chosen value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kinds(u32);

impl Kinds {
    const X: u32 = 1 << 0;
    const EXILED_WITH: u32 = 1 << 9;
    const EXILED_UNTIL: u32 = 1 << 10;
    const CHOSEN: u32 = 1 << 11;
    const REALLY: u32 = 1 << 12;
    const PUT_WITH: u32 = 1 << 13;
    const PHASED_OUT_UNDER: u32 = 1 << 14;
    const PART_OF: u32 = 1 << 15;
    const FACE_DOWN_UNDER: u32 = 1 << 16;
    const MORPHED: u32 = 1 << 17;
    const CLASS_LEVEL: u32 = 1 << 18;
    const SOLVED: u32 = 1 << 19;
    const COMBAT_BAND: u32 = 1 << 20;
    const PREPARED: u32 = 1 << 21;
    const CAST: u32 = 1 << 22;
    const EXILED_FROM_PILE: u32 = 1 << 23;
    const TURNS_UP: u32 = 1 << 24;
    const CAST_FROM_GRAVEYARD: u32 = 1 << 25;
    const CONTROLLED_BY: u32 = 1 << 26;
    /// May share its bit with a ninth kind of cost; readers check each memo's variant.
    const CONVOKED: u32 = 1 << 27;
    /// May share its bit with a tenth kind of cost; readers check each memo's variant.
    const MODES: u32 = 1 << 28;
    /// Shared by [`Memo::ColorsSpent`], [`Memo::ManaSpent`], and [`Memo::ColorSpent`];
    /// may also share its bit with an eleventh kind of cost; readers check each memo's variant.
    const MANA_SPENT: u32 = 1 << 29;
    /// May share its bit with a twelfth kind of cost; readers check each memo's variant.
    const DRAWN: u32 = 1 << 30;
    /// May share its bit with a thirteenth kind of cost; readers check each memo's variant.
    const COST_ATTACKED: u32 = 1 << 31;
    /// The kinds whose memo names a slot ([`Memo::names`]).
    const NAMING: u32 = Kinds::EXILED_WITH
        | Kinds::EXILED_UNTIL
        | Kinds::PUT_WITH
        | Kinds::PART_OF
        | Kinds::PREPARED
        | Kinds::EXILED_FROM_PILE
        | Kinds::CONVOKED
        | Kinds::COST_ATTACKED;
    /// The kinds whose memo may end as a new object arrives in the slot it names
    /// ([`State::forget_links_to`]).
    const LINKS: u32 = Kinds::EXILED_WITH
        | Kinds::PUT_WITH
        | Kinds::EXILED_UNTIL
        | Kinds::EXILED_FROM_PILE
        | Kinds::CONVOKED
        | Kinds::COST_ATTACKED;

    /// The bits of the kinds of cost in `paid`.
    #[inline]
    fn paid(paid: CastingKinds) -> u32 {
        // Cost kinds added after the first eight share the mask's five highest bits; readers
        // inspect each memo's variant.
        let [low, high] = paid.bits().to_le_bytes();
        debug_assert!(
            high < 32,
            "the memo index has room for thirteen casting kinds"
        );
        (u32::from(low) << 1) | (u32::from(high) << 27)
    }
}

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

    /// Convoke and drawn memos last until cleanup ([`Duration::EndOfTurn`]); every other
    /// memo lasts as long as its object and no longer.
    #[inline]
    fn expire(&mut self, ended: Duration) -> Ended {
        if ended == Duration::EndOfTurn && self.kinds.0 & (Kinds::CONVOKED | Kinds::DRAWN) != 0 {
            self.end(|e| !matches!(e.memo, Memo::Convoked(_) | Memo::Drawn))
        } else {
            Ended::default()
        }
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
    /// Has the object in `slot` remember `memo`: a permanent, of the spell it was and what it
    /// chose, as it enters; a card in exile, what exiled it. It remembers until it leaves its zone
    /// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)), and one thing of
    /// each variant of [`Memo`]. The layer results are stale from here if the layers read
    /// the memo. No event: it is part of how the object came to be where it is.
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
