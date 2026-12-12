//! [`Memo`]: one thing an object remembers, and how the store keeps each kind.
//! Implements: none. Describes each memo and how the store retains it.

use vellum_card::{CastingKinds, ManaColor, ModePicks};

use super::{Kinds, Layout, Link, ObjectMarks, Small, Zone, slot};
use crate::chosen::ChosenValue;
use crate::ids::Seat;
use crate::layout::Number;
use crate::player_set::PlayerSet;
use crate::relayout::number;

#[cfg(doc)]
use super::State;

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
    /// permanent's own, which outlasts the effect that made it (`vellum_card`'s
    /// `CastFace::DownTurnedUpWhenUsed`), kept by the spell and then by the permanent.
    TurnsUpWhenUsed,
    /// This permanent was a spell that its controller cast, which became it as it resolved:
    /// what "if you cast it" asks ([`vellum_card::Condition::Cast`]). A copy of a spell was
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
    /// The monstrous designation (see CR 701.37b): neither an ability nor a copiable value.
    Monstrous,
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
    /// ([`vellum_card::Ability::cast_from_graveyard_each_turn`]) this turn. Each turn begins
    /// with none ([`State::forget_used_this_turn`]); a permanent entering later is new.
    CastFromGraveyard,
    /// The controller the layer results last gave this permanent, where that is not its base
    /// controller: what the next results are compared with to find a permanent whose
    /// controller a static ability changed ([`State::note_control_changes`]). Kept only in a
    /// game with a card whose static ability changes control
    /// ([`crate::Capability::StaticControl`]).
    ControlledBy(Seat),
    /// This creature was tapped to convoke the spell named by the link, or the permanent that
    /// spell became as it resolved (see [CR 702.51a]). Written only in a game with a card
    /// that reads [`vellum_card::Objects::Convoked`] ([`crate::Capability::ReadsConvokers`]),
    /// re-pointed when the spell enters the battlefield, and removed when the spell leaves the
    /// stack any other way or at cleanup.
    ///
    /// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
    Convoked(Link<L>),
    /// The modes chosen for a spell on the stack (see CR 601.2b).
    Modes(ModePicks),
    /// The colors of mana spent to cast the spell on the stack, a bit per color in the order
    /// of `vellum_card`'s `ManaColor` (colorless has none), for its effect's
    /// `Amount::ColorsSpent`. Never 0. Written only in a game with a card that reads it
    /// ([`crate::Capability::ColorsSpent`]); a copy of the spell has none.
    ColorsSpent(u8),
    /// Total mana spent to cast the spell or permanent (`Amount::ManaSpent`, `Condition::SpentMana`).
    ManaSpent(L::Count),
    /// Per-color mana spent to cast the spell or permanent (`Condition::SpentMana`). Never 0.
    ColorSpent(ManaColor, L::Count),
    /// This card in a hand was drawn this turn: what "cards drawn this turn" reads
    /// (`vellum_card`'s `Objects::DrawnThisTurn`). Written as a card is drawn, only in a game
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
    /// The permanent used the ability at this index in the current turn.
    AbilityUsedThisTurn(u8),
    /// Statuses of the permanent that no copy effect copies and that end with it, a bit each
    /// ([`ObjectMarks`]), such as "doesn't untap during its controller's next untap step".
    /// Never empty, and at most one on a permanent: a new status joins the one memo
    /// ([`State::mark`]).
    Marks(ObjectMarks),
    /// This creature is paired with the creature the link names, by soulbond. Each creature
    /// of the pair has one, naming the other. They are paired while the link names the
    /// object in its slot now, both are creatures and one player controls both
    /// ([`State::paired_with`]). Written by soulbond as it resolves ([`State::pair`]).
    PairedWith(Link<L>),
    /// This creature is this player's Ring-bearer while that player controls it
    /// ([`State::set_ring_bearer`]). Being a Ring-bearer is no copiable value (see
    /// CR 701.54b), and the state-based checks end it once another player controls the
    /// creature ([`State::end_lost_ring_bearers`]).
    RingBearer(Seat),
    /// This battle's protector. No rule writes it yet.
    Protector(Seat),
    /// This face-down permanent was manifested or cloaked rather than cast face down, so it
    /// can be turned face up for its mana cost if it is a creature card. No rule writes it
    /// yet.
    Manifested,
    /// The zone this spell was cast from, kept by the spell only where its face reads it:
    /// rebound's "if this spell was cast from your hand". Aftermath needs none, since its half
    /// is cast only from a graveyard.
    CastFrom(Zone),
    /// One card spliced onto this spell: the spell has that card's effects after its own.
    /// One memo for each spliced card, in the order they were spliced.
    Spliced(L::Card),
    /// The number of times a multikicker cost was paid for this spell, kept by the spell and
    /// then by the permanent it becomes. Never 0. No rule writes it yet.
    Kicked(L::Count),
    /// The number of creatures this permanent devoured as it entered. Never 0. No rule
    /// writes it yet.
    Devoured(L::Count),
    /// The opponent who was promised this spell's gift, kept by the spell and then by the
    /// permanent it becomes. No rule writes it yet.
    GiftTo(Seat),
    /// This permanent activated its ability at this index, one that can be activated only
    /// once, as exhaust and power-up abilities can. The turn does not end it, unlike
    /// [`Memo::AbilityUsedThisTurn`].
    AbilityUsedOnce(u8),
    /// This permanent was chosen to be sacrificed for the emerge cost of the spell the link
    /// names, which is being cast (see [CR 702.119c]): "You choose which permanent to sacrifice as
    /// you choose to pay a spell's emerge cost (see rule 601.2b), and you sacrifice that
    /// permanent as you pay the total cost (see rule 601.2h)." Written only in a game with a
    /// face that has emerge, and gone when the permanent is sacrificed.
    ///
    /// [CR 702.119c]: https://yawgatog.com/resources/magic-rules/#R702119c
    EmergeWith(Link<L>),
}

impl<L: Layout> Memo<L> {
    /// The bits of its kinds in a store's [`Kinds`].
    #[inline]
    pub(super) fn kinds(self) -> u32 {
        match self {
            Memo::Paid(paid) => Kinds::paid(paid),
            Memo::X(_) | Memo::Kicked(_) | Memo::Devoured(_) => Kinds::X,
            Memo::ExiledWith(_) => Kinds::EXILED_WITH,
            Memo::ExiledUntil(_) => Kinds::EXILED_UNTIL,
            Memo::Chosen(_) => Kinds::CHOSEN,
            Memo::Really(_) => Kinds::REALLY,
            Memo::PutOntoBattlefieldWith(_) | Memo::PairedWith(_) => Kinds::PUT_WITH,
            Memo::PhasedOutUnder(_) => Kinds::PHASED_OUT_UNDER,
            Memo::PartOf(_) => Kinds::PART_OF,
            Memo::ExiledFromPileOf(_) => Kinds::EXILED_FROM_PILE,
            Memo::FaceDownUnder(_) => Kinds::FACE_DOWN_UNDER,
            Memo::Morphed | Memo::Manifested => Kinds::MORPHED,
            Memo::TurnsUpWhenUsed => Kinds::TURNS_UP,
            Memo::Cast | Memo::CastFrom(_) => Kinds::CAST,
            Memo::ClassLevel(_) => Kinds::CLASS_LEVEL,
            Memo::Solved | Memo::Monstrous | Memo::Marks(_) | Memo::RingBearer(_) => Kinds::SOLVED,
            Memo::CombatBand(_) => Kinds::COMBAT_BAND,
            Memo::Prepared(_) => Kinds::PREPARED,
            Memo::CastFromGraveyard | Memo::AbilityUsedThisTurn(_) | Memo::AbilityUsedOnce(_) => {
                Kinds::USED_THIS_TURN
            }
            Memo::ControlledBy(_) | Memo::Protector(_) | Memo::GiftTo(_) => Kinds::CONTROLLED_BY,
            Memo::Convoked(_) | Memo::EmergeWith(_) => Kinds::CONVOKED,
            Memo::Modes(_) | Memo::Spliced(_) => Kinds::MODES,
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
            | Memo::ColorSpent(_, _)
            | Memo::PairedWith(_)
            | Memo::RingBearer(_)
            | Memo::Protector(_)
            | Memo::Manifested
            | Memo::CastFrom(_)
            | Memo::Kicked(_)
            | Memo::Devoured(_)
            | Memo::GiftTo(_)
            | Memo::AbilityUsedOnce(_)
            | Memo::EmergeWith(_) => Zone::Battlefield,
            Memo::ExiledWith(_) | Memo::ExiledUntil(_) | Memo::ExiledFromPileOf(_) => Zone::Exile,
            Memo::PartOf(_) => Zone::Merged,
            Memo::Modes(_) | Memo::ColorsSpent(_) | Memo::Spliced(_) => Zone::Stack,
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
                Memo::TurnsUpWhenUsed
                    | Memo::ManaSpent(_)
                    | Memo::ColorSpent(_, _)
                    | Memo::CastFrom(_)
                    | Memo::Kicked(_)
                    | Memo::GiftTo(_)
            ) && zone == Zone::Stack)
    }

    /// Whether the layers read it: a static ability may apply only while a cost was paid,
    /// as one with impending does
    /// (see [CR 702.176a](https://yawgatog.com/resources/magic-rules/#R702176a)), while a
    /// creature is paired or is a Ring-bearer, or while it is renowned or saddled.
    #[inline]
    pub(super) fn layer_input(self) -> bool {
        match self {
            Memo::Paid(_)
            | Memo::ClassLevel(_)
            | Memo::Solved
            | Memo::Monstrous
            | Memo::PairedWith(_)
            | Memo::RingBearer(_) => true,
            Memo::Marks(marks) => marks.intersects(ObjectMarks::LAYER_INPUTS),
            Memo::X(_)
            | Memo::ExiledWith(_)
            | Memo::ExiledUntil(_)
            | Memo::Chosen(_)
            | Memo::Really(_)
            | Memo::PutOntoBattlefieldWith(_)
            | Memo::PhasedOutUnder(_)
            | Memo::PartOf(_)
            | Memo::FaceDownUnder(_)
            | Memo::ExiledFromPileOf(_)
            | Memo::Morphed
            | Memo::TurnsUpWhenUsed
            | Memo::Cast
            | Memo::CombatBand(_)
            | Memo::Prepared(_)
            | Memo::CastFromGraveyard
            | Memo::ControlledBy(_)
            | Memo::Convoked(_)
            | Memo::Modes(_)
            | Memo::ColorsSpent(_)
            | Memo::ManaSpent(_)
            | Memo::ColorSpent(..)
            | Memo::Drawn
            | Memo::CostAttackedPlayer(_)
            | Memo::CostAttackedPlaneswalker(_)
            | Memo::AbilityUsedThisTurn(_)
            | Memo::Protector(_)
            | Memo::Manifested
            | Memo::CastFrom(_)
            | Memo::Spliced(_)
            | Memo::Kicked(_)
            | Memo::Devoured(_)
            | Memo::GiftTo(_)
            | Memo::AbilityUsedOnce(_)
            | Memo::EmergeWith(_) => false,
        }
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
            | Memo::CostAttackedPlayer(_)
            | Memo::RingBearer(_)
            | Memo::Protector(_)
            | Memo::Manifested
            | Memo::CastFrom(_)
            | Memo::Spliced(_)
            | Memo::Kicked(_)
            | Memo::Devoured(_)
            | Memo::GiftTo(_)
            | Memo::AbilityUsedOnce(_) => None,
            Memo::Prepared(copy) => copy,
            Memo::ExiledWith(link)
            | Memo::PutOntoBattlefieldWith(link)
            | Memo::ExiledUntil(link)
            | Memo::ExiledFromPileOf(link)
            | Memo::Convoked(link)
            | Memo::CostAttackedPlaneswalker(link)
            | Memo::PairedWith(link)
            | Memo::EmergeWith(link) => Some(link.slot),
            Memo::PartOf(of) => Some(of),
        }
    }

    /// Whether it says something, and of an exiler that is where such a memo needs it:
    /// what the store's invariant holds each memo to, given the zone of the object in a
    /// slot.
    pub(super) fn holds(self, zone: impl Fn(L::Slot) -> Zone) -> bool {
        match self {
            Memo::X(x)
            | Memo::ManaSpent(x)
            | Memo::ColorSpent(_, x)
            | Memo::Kicked(x)
            | Memo::Devoured(x) => !x.is_zero(),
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
            | Memo::CostAttackedPlaneswalker(_)
            // A pairing ends when the link no longer names the creature in its slot, which its
            // reader tests.
            | Memo::PairedWith(_)
            | Memo::RingBearer(_)
            | Memo::Protector(_)
            | Memo::Manifested
            | Memo::CastFrom(_)
            | Memo::Spliced(_)
            | Memo::GiftTo(_)
            | Memo::AbilityUsedOnce(_) => true,
            // The spell is on the stack while it is being cast, the only time the memo lives.
            Memo::EmergeWith(spell) => zone(spell.slot) == Zone::Stack,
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
            Memo::PairedWith(link) => Memo::PairedWith(link.relayout()),
            Memo::RingBearer(player) => Memo::RingBearer(player),
            Memo::Protector(player) => Memo::Protector(player),
            Memo::Manifested => Memo::Manifested,
            Memo::CastFrom(zone) => Memo::CastFrom(zone),
            Memo::Spliced(card) => Memo::Spliced(crate::relayout::card(card)),
            Memo::Kicked(times) => Memo::Kicked(number(times)),
            Memo::Devoured(count) => Memo::Devoured(number(count)),
            Memo::GiftTo(player) => Memo::GiftTo(player),
            Memo::AbilityUsedOnce(ability) => Memo::AbilityUsedOnce(ability),
            Memo::EmergeWith(link) => Memo::EmergeWith(link.relayout()),
        }
    }

    /// Whether `other` duplicates this memo on the same object. A permanent can use
    /// several different abilities or convoke several different spells in a turn.
    #[inline]
    pub(super) fn same_variant(self, other: Memo<L>) -> bool {
        match (self, other) {
            (Memo::Convoked(a), Memo::Convoked(b)) => a == b,
            (Memo::ColorSpent(a, _), Memo::ColorSpent(b, _)) => a == b,
            (Memo::AbilityUsedThisTurn(a), Memo::AbilityUsedThisTurn(b))
            | (Memo::AbilityUsedOnce(a), Memo::AbilityUsedOnce(b)) => a == b,
            // Several cards may be spliced onto one spell, two copies of one card among them
            // (see CR 702.47b: "You can't splice any one card onto the same spell more than
            // once", which says nothing of another card with the same name).
            (Memo::Spliced(_), Memo::Spliced(_)) => false,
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
