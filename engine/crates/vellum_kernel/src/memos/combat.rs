//! Combat bands in the memo store, and what the creature a cost returned was attacking.
//!
//! Implements: CR 702.22e, CR 702.22f

use super::{Kinds, Link, Memo, Memos};
use crate::fit::Misfit;
use crate::fixed::Full;
use crate::ids::SlotId as _;
use crate::layout::Layout;
use crate::object::AttackTarget;
use crate::state::{State, Zone};

impl<L: Layout> State<L> {
    /// The declared bands, represented by one record per member in the fixed Memos queue.
    /// Each pair contains a member and the ID shared by all members of its band.
    pub fn band_members(&self) -> impl Iterator<Item = (L::Slot, L::Slot)> + '_ {
        self.memos.of(Kinds::COMBAT_BAND).iter().filter_map(|e| {
            if let Memo::CombatBand(band) = e.memo {
                Some((e.slot, band))
            } else {
                None
            }
        })
    }

    /// The declared band of an attacker, if any.
    pub fn combat_band(&self, member: L::Slot) -> Option<L::Slot> {
        self.band_members()
            .find_map(|(slot, band)| (slot == member).then_some(band))
    }

    /// Removes a member from its band, or ends all bands when combat ends.
    /// Under [CR 702.22e], "Once an attacking band has been announced, it lasts for the
    /// rest of combat". Under [CR 702.22f], "An attacking creature that’s removed from
    /// combat is also removed from the band it was in." A zone change also ends its memo.
    ///
    /// [CR 702.22e]: https://yawgatog.com/resources/magic-rules/#R70222e
    /// [CR 702.22f]: https://yawgatog.com/resources/magic-rules/#R70222f
    #[inline]
    pub(crate) fn forget_combat_bands(&mut self, member: Option<L::Slot>) {
        if self.memos.kinds.0 & Kinds::COMBAT_BAND != 0 {
            self.end_combat_bands(member);
        }
    }

    #[cold]
    #[inline(never)]
    fn end_combat_bands(&mut self, member: Option<L::Slot>) {
        let done = self.memos.end(|e| {
            !matches!(e.memo, Memo::CombatBand(_)) || member.is_some_and(|slot| slot != e.slot)
        });
        self.settle_ended(done);
    }
}

impl<L: Layout> State<L> {
    /// Has the card in `card`, in its owner's hand, remember what `target` names: what a
    /// creature returned to pay the cost of the card's ability was attacking, which that
    /// ability puts the card onto the battlefield attacking (see [CR 702.49c]): "The creature
    /// put onto the battlefield with the ninjutsu ability enters attacking the same player,
    /// planeswalker, or battle as the creature that was returned to its owner's hand." It
    /// replaces what an earlier activation had the card remember: the latest activation's
    /// ability is the first to resolve. A creature attacking a planeswalker that was removed
    /// from combat attacks nothing, and the card remembers nothing.
    ///
    /// [CR 702.49c]: https://yawgatog.com/resources/magic-rules/#R70249c
    #[cold]
    #[inline(never)]
    pub fn remember_cost_attacked(
        &mut self,
        card: L::Slot,
        target: AttackTarget<L>,
    ) -> Result<(), Full> {
        if self.memos.kinds.0 & Kinds::COST_ATTACKED != 0 {
            let done = self.memos.end(|e| {
                !(e.slot == card
                    && matches!(
                        e.memo,
                        Memo::CostAttackedPlayer(_) | Memo::CostAttackedPlaneswalker(_)
                    ))
            });
            self.settle_ended(done);
        }
        let memo = match target {
            AttackTarget::Player(player) => Memo::CostAttackedPlayer(player),
            // A battle is remembered as a planeswalker is, by a link to the permanent, and read
            // back as a battle while it is one.
            AttackTarget::Planeswalker(walker) | AttackTarget::Battle(walker) => {
                Memo::CostAttackedPlaneswalker(Link::to(self.object_ref(walker)))
            }
            AttackTarget::Removed => return Ok(()),
        };
        self.remember(card, memo)
    }

    /// What the card in `card` remembers its ability's cost's creature was attacking
    /// ([`State::remember_cost_attacked`]): a player, or a planeswalker that is still the
    /// same object on the battlefield. `None` if it remembers nothing, or a planeswalker that
    /// has left (see CR 508.4a).
    #[inline]
    pub fn cost_attacked(&self, card: L::Slot) -> Option<AttackTarget<L>> {
        self.memos
            .find(Kinds::COST_ATTACKED, card, |memo| match memo {
                Memo::CostAttackedPlayer(player) => Some(AttackTarget::Player(player)),
                Memo::CostAttackedPlaneswalker(link) => (link.is(self.object_ref(link.slot))
                    && self.object(link.slot).zone == Zone::Battlefield)
                    .then(|| self.attacked_permanent(link.slot)),
                Memo::Paid(_)
                | Memo::X(_)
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
                | Memo::ClassLevel(_)
                | Memo::Solved
                | Memo::Monstrous
                | Memo::Marks(_)
                | Memo::CombatBand(_)
                | Memo::Prepared(_)
                | Memo::AbilityUsedThisTurn(_)
                | Memo::CastFromGraveyard
                | Memo::ManaSpent(_)
                | Memo::ColorSpent(_, _)
                | Memo::ControlledBy(_)
                | Memo::Convoked(_)
                | Memo::Modes(_)
                | Memo::ColorsSpent(_)
                | Memo::Drawn
                | Memo::PairedWith(_)
                | Memo::RingBearer(_)
                | Memo::Protector(_)
                | Memo::Manifested
                | Memo::CastFrom(_)
                | Memo::Spliced(_)
                | Memo::Kicked(_)
                | Memo::Devoured(_)
                | Memo::GiftTo(_)
                | Memo::AbilityUsedOnce(_)
                | Memo::EmergeWith(_) => None,
            })
    }
}

impl<L: Layout> State<L> {
    /// What attacking the permanent in `slot` is: a battle while it is one, and otherwise a
    /// planeswalker.
    #[inline]
    fn attacked_permanent(&self, slot: L::Slot) -> AttackTarget<L> {
        if self
            .derived(slot)
            .types
            .contains(vellum_card::Types::BATTLE)
        {
            AttackTarget::Battle(slot)
        } else {
            AttackTarget::Planeswalker(slot)
        }
    }
}

impl<L: Layout> Memos<L> {
    /// A band ID can still name a slot after its first member leaves combat.
    /// Check that it can be carried over even when the slot is now empty.
    pub(super) fn combat_fits<M: Layout>(&self) -> Result<(), Misfit> {
        for entry in self.of(Kinds::COMBAT_BAND) {
            if let Memo::CombatBand(band) = entry.memo
                && band.to::<M::Slot>().is_none()
            {
                return Err(Misfit::IndexTooWide {
                    index: band.index(),
                });
            }
        }
        Ok(())
    }
}
