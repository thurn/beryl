//! Companion ([CR 702.139a]), a keyword ability that works outside the game: the condition
//! a starting deck must fulfil.
//!
//! [CR 702.139a]: https://yawgatog.com/resources/magic-rules/#R702139a

use super::{Ability, AbilityKind, OfKind};
use crate::filter::Filter;
use crate::ids::ZoneSet;

/// A condition on a starting deck: "each [card `each` accepts] in your starting deck [passes
/// `has`]". Each card is read as it is outside the game, a split card with both halves'
/// characteristics, and X in a mana cost counts as 0.
#[derive(Clone, Copy, Debug)]
pub struct DeckCondition {
    pub each: Filter,
    pub has: Filter,
}

impl Ability {
    /// "Companion—Each [card `condition.each` accepts] in your starting deck [passes
    /// `condition.has`]" ([CR 702.139a]): "Companion is a keyword ability that functions
    /// outside the game. It’s written as “Companion—[Condition].” Before the game begins, you
    /// may reveal one card you own from outside the game with a companion ability whose
    /// condition is fulfilled by your starting deck." The ability works in no zone: the rules
    /// read it of the cards outside the game before the game begins.
    ///
    /// [CR 702.139a]: https://yawgatog.com/resources/magic-rules/#R702139a
    pub const fn companion(condition: &'static DeckCondition) -> Ability {
        Ability {
            of_kind: OfKind::Companion(condition),
            zones: ZoneSet::NONE,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The condition of a companion ability ([`Ability::companion`]).
    pub const fn companion_condition(&self) -> Option<&'static DeckCondition> {
        match self.of_kind {
            OfKind::Companion(condition) => Some(condition),
            OfKind::OpeningHand
            | OfKind::Commander(_)
            | OfKind::Reconfigure
            | OfKind::None
            | OfKind::CostLessBy(_)
            | OfKind::Channel(_)
            | OfKind::Cycling
            | OfKind::Keyword(_)
            | OfKind::Trigger(_)
            | OfKind::Layer(_)
            | OfKind::CastWhileSearching
            | OfKind::Escape
            | OfKind::CantSpendMana
            | OfKind::CastSelfFrom(_)
            | OfKind::Affinity
            | OfKind::Toxic(_)
            | OfKind::SplitSecond
            | OfKind::Daybound
            | OfKind::Nightbound
            | OfKind::Craft
            | OfKind::StartYourEngines
            | OfKind::CastFromGraveyard(_)
            | OfKind::BandsWithOther(_)
            | OfKind::SpecialAction
            | OfKind::Splice(_)
            | OfKind::Rebound
            | OfKind::Echo
            | OfKind::UnearthExile
            | OfKind::CastSelfUsing(..)
            | OfKind::Replacement(_)
            | OfKind::ManaChange(_)
            | OfKind::Mana(..) => None,
        }
    }
}
