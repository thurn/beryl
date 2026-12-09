//! Storage metadata and layout conversion for a memo.
//! Implements: none. Describes how the store retains each memo.

use super::{Kinds, Layout, Memo, Zone, slot};
use crate::layout::Number;
use crate::relayout::number;

impl<L: Layout> Memo<L> {
    /// The bits of its kinds in a store's [`Kinds`].
    #[inline]
    pub(super) fn kinds(self) -> u32 {
        match self {
            Memo::Paid(paid) => Kinds::paid(paid),
            Memo::X(_) => Kinds::X,
            Memo::ExiledWith(_) => Kinds::EXILED_WITH,
            Memo::ExiledUntil(_) => Kinds::EXILED_UNTIL,
            Memo::Chosen(_) => Kinds::CHOSEN,
            Memo::Really(_) => Kinds::REALLY,
            Memo::PutOntoBattlefieldWith(_) => Kinds::PUT_WITH,
            Memo::PhasedOutUnder(_) => Kinds::PHASED_OUT_UNDER,
            Memo::PartOf(_) => Kinds::PART_OF,
            Memo::ExiledFromPileOf(_) => Kinds::EXILED_FROM_PILE,
            Memo::FaceDownUnder(_) => Kinds::FACE_DOWN_UNDER,
            Memo::Morphed => Kinds::MORPHED,
            Memo::TurnsUpWhenUsed => Kinds::TURNS_UP,
            Memo::Cast => Kinds::CAST,
            Memo::ClassLevel(_) => Kinds::CLASS_LEVEL,
            Memo::Solved | Memo::Monstrous | Memo::Marks(_) => Kinds::SOLVED,
            Memo::CombatBand(_) => Kinds::COMBAT_BAND,
            Memo::Prepared(_) => Kinds::PREPARED,
            Memo::CastFromGraveyard | Memo::AbilityUsedThisTurn(_) => Kinds::USED_THIS_TURN,
            Memo::ControlledBy(_) => Kinds::CONTROLLED_BY,
            Memo::Convoked(_) => Kinds::CONVOKED,
            Memo::Modes(_) => Kinds::MODES,
            Memo::ColorsSpent(_) | Memo::ManaSpent(_) | Memo::ColorSpent(_, _) => Kinds::MANA_SPENT,
            Memo::Drawn => Kinds::DRAWN,
            Memo::CostAttackedPlayer(_) | Memo::CostAttackedPlaneswalker(_) => Kinds::COST_ATTACKED,
        }
    }

    /// The zone of an object that remembers it: a permanent remembers its spell, a card in
    /// exile what exiled it.
    #[inline]
    pub(super) fn zone(self) -> Zone {
        match self {
            Memo::Paid(_)
            | Memo::X(_)
            | Memo::Chosen(_)
            | Memo::Really(_)
            | Memo::PutOntoBattlefieldWith(_)
            | Memo::PhasedOutUnder(_)
            | Memo::ControlledBy(_)
            | Memo::FaceDownUnder(_)
            | Memo::Morphed
            | Memo::TurnsUpWhenUsed
            | Memo::AbilityUsedThisTurn(_)
            | Memo::CastFromGraveyard
            | Memo::Cast
            | Memo::ClassLevel(_)
            | Memo::CombatBand(_)
            | Memo::Solved
            | Memo::Monstrous
            | Memo::Marks(_)
            | Memo::Prepared(_)
            | Memo::Convoked(_)
            | Memo::ManaSpent(_)
            | Memo::ColorSpent(_, _) => Zone::Battlefield,
            Memo::ExiledWith(_) | Memo::ExiledUntil(_) | Memo::ExiledFromPileOf(_) => Zone::Exile,
            Memo::PartOf(_) => Zone::Merged,
            Memo::Modes(_) | Memo::ColorsSpent(_) => Zone::Stack,
            Memo::Drawn | Memo::CostAttackedPlayer(_) | Memo::CostAttackedPlaneswalker(_) => {
                Zone::Hand
            }
        }
    }

    /// Whether an object in `zone` may remember it: one in [`Memo::zone`], and for the memo
    /// of a spell cast face down that turns face up as it is used, a spell on the stack too.
    #[inline]
    pub(super) fn held_in(self, zone: Zone) -> bool {
        zone == self.zone()
            || (matches!(
                self,
                Memo::TurnsUpWhenUsed | Memo::ManaSpent(_) | Memo::ColorSpent(_, _)
            ) && zone == Zone::Stack)
    }

    /// Whether the layers read it: a static ability may apply only while a cost was paid,
    /// as one with impending does
    /// (see [CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a)).
    #[inline]
    pub(super) fn layer_input(self) -> bool {
        matches!(
            self,
            Memo::Paid(_) | Memo::ClassLevel(_) | Memo::Solved | Memo::Monstrous
        )
    }

    /// The slot it names beside the object that remembers it: what exiled the card. A
    /// kind that names one has its bit in [`Kinds::NAMING`], which the store's invariant
    /// holds it to.
    #[inline]
    pub(super) fn names(self) -> Option<L::Slot> {
        match self {
            Memo::Paid(_)
            | Memo::X(_)
            | Memo::Chosen(_)
            | Memo::Really(_)
            | Memo::PhasedOutUnder(_)
            | Memo::ControlledBy(_)
            | Memo::FaceDownUnder(_)
            | Memo::Morphed
            | Memo::TurnsUpWhenUsed
            | Memo::AbilityUsedThisTurn(_)
            | Memo::CastFromGraveyard
            | Memo::Cast
            | Memo::ClassLevel(_)
            | Memo::CombatBand(_)
            | Memo::Solved
            | Memo::Monstrous
            | Memo::Marks(_)
            | Memo::Modes(_)
            | Memo::ColorsSpent(_)
            | Memo::ManaSpent(_)
            | Memo::ColorSpent(_, _)
            | Memo::Drawn
            | Memo::CostAttackedPlayer(_) => None,
            Memo::Prepared(copy) => copy,
            Memo::ExiledWith(link)
            | Memo::PutOntoBattlefieldWith(link)
            | Memo::ExiledUntil(link)
            | Memo::ExiledFromPileOf(link)
            | Memo::Convoked(link)
            | Memo::CostAttackedPlaneswalker(link) => Some(link.slot),
            Memo::PartOf(of) => Some(of),
        }
    }

    /// Whether it says something, and of an exiler that is where such a memo needs it:
    /// what the store's invariant holds each memo to, given the zone of the object in a
    /// slot.
    pub(super) fn holds(self, zone: impl Fn(L::Slot) -> Zone) -> bool {
        match self {
            Memo::X(x) | Memo::ManaSpent(x) | Memo::ColorSpent(_, x) => !x.is_zero(),
            Memo::ClassLevel(level) => level > 1,
            Memo::Paid(paid) => !paid.is_empty(),
            Memo::Marks(marks) => !marks.is_empty(),
            Memo::Modes(picks) => !picks.is_empty(),
            // Some color, and only the five.
            Memo::ColorsSpent(colors) => colors != 0 && colors < 1 << 5,
            Memo::Chosen(value) => value.holds(),
            // A card exiled with an object stays exiled with it, and a permanent put onto the
            // battlefield with one stays linked to it, after the object has left its zone or,
            // as a token, ceased to exist: an ability of it may still be on the stack
            // (see CR 113.7a).
            Memo::ExiledWith(_)
            | Memo::PutOntoBattlefieldWith(_)
            | Memo::Convoked(_)
            | Memo::Really(_)
            | Memo::PhasedOutUnder(_)
            | Memo::ControlledBy(_)
            | Memo::Morphed
            | Memo::TurnsUpWhenUsed
            | Memo::AbilityUsedThisTurn(_)
            | Memo::CastFromGraveyard
            | Memo::Cast
            | Memo::Solved
            | Memo::Monstrous
            | Memo::Drawn
            | Memo::CombatBand(_)
            // The planeswalker may have left since: the creature then attacks nothing.
            | Memo::CostAttackedPlayer(_)
            | Memo::CostAttackedPlaneswalker(_) => true,
            // Somebody knew the face-down card: at least its controller (see CR 708.5).
            Memo::FaceDownUnder(knew) => !knew.is_empty(),
            // The card of the permanent it was under left a card or a token in its slot.
            Memo::ExiledFromPileOf(by) => zone(by.slot) != Zone::Nowhere,
            // An object exiled "until" its exiler leaves returns as it leaves (see CR 610.3).
            Memo::ExiledUntil(by) => zone(by.slot) == Zone::Battlefield,
            // A card is part of a permanent only while it is on the battlefield.
            Memo::PartOf(of) => zone(of) == Zone::Battlefield,
            Memo::Prepared(copy) => {
                copy.is_none_or(|copy| matches!(zone(copy), Zone::Exile | Zone::Stack))
            }
        }
    }

    /// The memo in layout `M`: a slot it names at the same number.
    pub(super) fn relayout<M: Layout>(self) -> Memo<M> {
        match self {
            Memo::Paid(paid) => Memo::Paid(paid),
            Memo::X(x) => Memo::X(number(x)),
            Memo::ExiledWith(link) => Memo::ExiledWith(link.relayout()),
            Memo::ExiledUntil(by) => Memo::ExiledUntil(by.relayout()),
            Memo::Chosen(value) => Memo::Chosen(value.relayout()),
            Memo::Really(card) => Memo::Really(crate::relayout::card(card)),
            Memo::PutOntoBattlefieldWith(link) => Memo::PutOntoBattlefieldWith(link.relayout()),
            Memo::PhasedOutUnder(player) => Memo::PhasedOutUnder(player),
            Memo::ControlledBy(player) => Memo::ControlledBy(player),
            Memo::PartOf(of) => Memo::PartOf(slot(of)),
            Memo::ExiledFromPileOf(by) => Memo::ExiledFromPileOf(by.relayout()),
            Memo::FaceDownUnder(knew) => Memo::FaceDownUnder(knew),
            Memo::Morphed => Memo::Morphed,
            Memo::TurnsUpWhenUsed => Memo::TurnsUpWhenUsed,
            Memo::Cast => Memo::Cast,
            Memo::ClassLevel(level) => Memo::ClassLevel(level),
            Memo::Solved => Memo::Solved,
            Memo::Monstrous => Memo::Monstrous,
            Memo::Marks(marks) => Memo::Marks(marks),
            Memo::CombatBand(band) => Memo::CombatBand(slot(band)),
            Memo::Prepared(copy) => Memo::Prepared(copy.map(slot)),
            Memo::CastFromGraveyard => Memo::CastFromGraveyard,
            Memo::AbilityUsedThisTurn(ability) => Memo::AbilityUsedThisTurn(ability),
            Memo::Convoked(link) => Memo::Convoked(link.relayout()),
            Memo::Modes(picks) => Memo::Modes(picks),
            Memo::ColorsSpent(colors) => Memo::ColorsSpent(colors),
            Memo::ManaSpent(total) => Memo::ManaSpent(number(total)),
            Memo::ColorSpent(color, count) => Memo::ColorSpent(color, number(count)),
            Memo::Drawn => Memo::Drawn,
            Memo::CostAttackedPlayer(player) => Memo::CostAttackedPlayer(player),
            Memo::CostAttackedPlaneswalker(link) => Memo::CostAttackedPlaneswalker(link.relayout()),
        }
    }

    /// Whether `other` duplicates this memo on the same object. A permanent can use
    /// several different abilities or convoke several different spells in a turn.
    #[inline]
    pub(super) fn same_variant(self, other: Memo<L>) -> bool {
        match (self, other) {
            (Memo::Convoked(a), Memo::Convoked(b)) => a == b,
            (Memo::ColorSpent(a, _), Memo::ColorSpent(b, _)) => a == b,
            (Memo::AbilityUsedThisTurn(a), Memo::AbilityUsedThisTurn(b)) => a == b,
            // A card remembers one thing its cost's creature attacked, a player or a
            // planeswalker.
            (
                Memo::CostAttackedPlayer(_) | Memo::CostAttackedPlaneswalker(_),
                Memo::CostAttackedPlayer(_) | Memo::CostAttackedPlaneswalker(_),
            ) => true,
            _ => std::mem::discriminant(&self) == std::mem::discriminant(&other),
        }
    }
}
