//! Daybound and nightbound, the keyword abilities of the day and night designations.

use super::{Ability, AbilityKind, OfKind};
use crate::ids::ZoneSet;

impl Ability {
    /// Daybound ([CR 702.145b]): "Daybound is found on the front faces of some double-faced
    /// cards and represents three static abilities." It has no effect of its own: the rules
    /// read it of a permanent to make it day, to transform it as it becomes night, to put it
    /// onto the battlefield transformed at night and to refuse every other transform. The
    /// Innistrad: Midnight Hunt and Crimson Vow werewolves have it, as Outland Liberator and
    /// Brutal Cathar do.
    ///
    /// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
    pub const fn daybound() -> Ability {
        Ability {
            of_kind: OfKind::Daybound,
            zones: ZoneSet::BATTLEFIELD,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Nightbound ([CR 702.145e]): "Nightbound is found on the back faces of some double-faced
    /// cards and represents two static abilities." Read by the rules as [`Ability::daybound`]
    /// is. Frenzied Trapbreaker and Moonrage Brute have it.
    ///
    /// [CR 702.145e]: https://yawgatog.com/resources/magic-rules/#R702145e
    pub const fn nightbound() -> Ability {
        Ability {
            of_kind: OfKind::Nightbound,
            zones: ZoneSet::BATTLEFIELD,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Whether this is daybound ([`Ability::daybound`]).
    pub const fn is_daybound(&self) -> bool {
        matches!(self.of_kind, OfKind::Daybound)
    }

    /// Whether this is nightbound ([`Ability::nightbound`]).
    pub const fn is_nightbound(&self) -> bool {
        matches!(self.of_kind, OfKind::Nightbound)
    }
}
