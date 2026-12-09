//! [`TriggeredAbility`]: which triggered ability of a card a stack entry, a waiting trigger or a
//! delayed trigger names.
//!
//! Implements: none. Names triggered abilities in one byte.

use vellum_card::{AbilityIx, CastingIx, Castings, FaceAbility, GrantIx};

#[cfg(doc)]
use crate::layout::Small;

/// A triggered ability's identity in one byte, as the stack and waiting triggers store it.
/// The face's own abilities occupy 0 through 63. Grants start at 128, as in
/// [`FaceAbility::number`]. The space between them holds delayed abilities from casting
/// options, by index in the face's casting options, and, at its top, the delayed ability
/// earthbend creates, which no face lists ([`TriggeredAbility::earthbend`]).
/// Two bytes in each record would cost a [`Small`] state 312 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TriggeredAbility(u8);

const _: () = assert!(
    (TriggeredAbility::CASTING_START as usize) + Castings::MOST
        <= TriggeredAbility::EARTHBEND as usize
);

impl TriggeredAbility {
    const CASTING_START: u8 = 64;
    /// Above every casting option's delayed ability (`Castings::MOST` of them) and below the
    /// grants, so no face's own number can be it.
    const EARTHBEND: u8 = 127;

    /// The delayed triggered ability earthbend creates (see CR 701.66a): "When that land dies
    /// or is put into exile, return it to the battlefield tapped under your control." It is
    /// [`vellum_card::EARTHBEND_RETURN`], whatever the card that earthbent.
    pub const fn earthbend() -> TriggeredAbility {
        TriggeredAbility(Self::EARTHBEND)
    }

    /// Whether this is [`TriggeredAbility::earthbend`].
    #[inline]
    pub const fn is_earthbend(self) -> bool {
        self.0 == Self::EARTHBEND
    }

    /// The ability the face's casting option at `option` supplies: a delayed ability it
    /// creates on resolution, or one that triggers as the spell is cast.
    pub const fn from_casting(option: CastingIx) -> TriggeredAbility {
        assert!((option.get() as usize) < Castings::MOST);
        TriggeredAbility(Self::CASTING_START + option.get())
    }

    /// The identifier used by the stack view and trigger-order decisions.
    pub const fn number(self) -> u8 {
        self.0
    }

    /// `ability` in one byte.
    #[inline]
    pub const fn of(ability: FaceAbility) -> TriggeredAbility {
        TriggeredAbility(ability.number())
    }

    /// The face's own ability at `index`.
    #[inline]
    pub const fn own(index: AbilityIx) -> TriggeredAbility {
        TriggeredAbility::of(FaceAbility::Own(index))
    }

    /// The triggered ability the reference names on `face`.
    #[inline]
    pub fn of_face(self, face: &'static vellum_card::Face) -> &'static vellum_card::Ability {
        if self.0 < Self::CASTING_START {
            &face.abilities[usize::from(self.0)]
        } else if self.0 & 128 != 0 {
            &face.grants[usize::from(self.0 & 127)]
        } else {
            self.casting_trigger(face)
        }
    }

    #[cold]
    #[inline(never)]
    fn casting_trigger(self, face: &'static vellum_card::Face) -> &'static vellum_card::Ability {
        if self.is_earthbend() {
            return &vellum_card::EARTHBEND_RETURN;
        }
        match face.casting[usize::from(self.0 - Self::CASTING_START)].trigger() {
            Some((
                vellum_card::OptionTrigger::Resolution | vellum_card::OptionTrigger::Cast,
                ability,
            )) => ability,
            _ => unreachable!("the casting option supplies the triggered ability"),
        }
    }

    /// The ability on the face, if this reference names an own or granted ability.
    #[inline]
    pub const fn face_ability(self) -> Option<FaceAbility> {
        if self.0 < Self::CASTING_START {
            Some(FaceAbility::Own(AbilityIx::new(self.0)))
        } else if self.0 & 128 != 0 {
            Some(FaceAbility::Grant(GrantIx::new(self.0 & 127)))
        } else {
            None
        }
    }
}
