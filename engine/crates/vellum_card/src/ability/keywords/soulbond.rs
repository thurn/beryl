//! Soulbond ([CR 702.95a]): two triggered abilities, one for this creature entering and one
//! for another creature entering, each of whose effects is a static of this file, which the
//! renderer recognizes by its address.
//!
//! [CR 702.95a]: https://yawgatog.com/resources/magic-rules/#R70295a

use crate::characteristics::Types;
use crate::effect::{Amount, Comparison, Condition, Effect, KeywordEffect, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::trigger::{Subject, Trigger, TriggerEvent};
use crate::{Ability, Behavior};

/// "Creature you control" that is unpaired.
const UNPAIRED_CREATURE_YOU_CONTROL: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Whose(&Players::You),
    Filter::Unpaired,
]);

/// "Another unpaired creature you control".
static OTHER_UNPAIRED: Objects = Objects::Other(&Objects::All {
    zone: Zone::Battlefield,
    filter: UNPAIRED_CREATURE_YOU_CONTROL,
});

/// The first ability's intervening "if": "if you control both this creature and another
/// creature and both are unpaired".
static THIS_AND_ANOTHER_UNPAIRED: Condition = Condition::All(&[
    Condition::Is(Objects::This, UNPAIRED_CREATURE_YOU_CONTROL),
    Condition::Compare(
        Amount::Count(&OTHER_UNPAIRED),
        Comparison::AtLeast,
        Amount::Fixed(1),
    ),
]);

/// The first ability's effect, "you may pair this creature with another unpaired creature you
/// control".
pub(crate) static PAIR_WITH_ANOTHER: Effect = Effect::Keyword(&KeywordEffect::Pair {
    with: OTHER_UNPAIRED,
});

/// The second ability's trigger, "whenever another creature you control enters".
static ANOTHER_ENTERS: Trigger = Trigger::of(
    TriggerEvent::Enters,
    Subject::Another(Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Whose(&Players::You),
    ])),
);

/// The second ability's intervening "if": "if you control both it and this creature and both
/// are unpaired".
static BOTH_UNPAIRED: Condition = Condition::All(&[
    Condition::Is(Objects::This, UNPAIRED_CREATURE_YOU_CONTROL),
    Condition::Is(Objects::TriggeredOn, UNPAIRED_CREATURE_YOU_CONTROL),
]);

/// The second ability's effect, "you may pair that creature with this creature".
pub(crate) static PAIR_WITH_IT: Effect = Effect::Keyword(&KeywordEffect::Pair {
    with: Objects::TriggeredOn,
});

impl Ability {
    /// Soulbond's first ability ([CR 702.95a]): "When this creature enters, if you control
    /// both this creature and another creature and both are unpaired, you may pair this
    /// creature with another unpaired creature you control for as long as both remain
    /// creatures on the battlefield under your control". [`Ability::soulbond_other`] must
    /// follow it on the face, and the keyword line of this one says both. Wolfir Silverheart,
    /// Deadeye Navigator and Druid's Familiar have it.
    ///
    /// [CR 702.95a]: https://yawgatog.com/resources/magic-rules/#R70295a
    pub const fn soulbond() -> Ability {
        Ability::triggered(&Trigger::ENTERS)
            .only_if(&THIS_AND_ANOTHER_UNPAIRED)
            .effect(&PAIR_WITH_ANOTHER)
    }

    /// Soulbond's second ability ([CR 702.95a]): "Whenever another creature you control
    /// enters, if you control both that creature and this one and both are unpaired, you may
    /// pair that creature with this creature for as long as both remain creatures on the
    /// battlefield under your control". It follows [`Ability::soulbond`], whose keyword line
    /// says it.
    ///
    /// [CR 702.95a]: https://yawgatog.com/resources/magic-rules/#R70295a
    pub const fn soulbond_other() -> Ability {
        Ability::triggered(&ANOTHER_ENTERS)
            .only_if(&BOTH_UNPAIRED)
            .effect(&PAIR_WITH_IT)
    }

    /// Whether this ability is soulbond's first ability ([`Ability::soulbond`]).
    pub fn is_soulbond(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const PAIR_WITH_ANOTHER))
    }

    /// Whether this ability is soulbond's second ability ([`Ability::soulbond_other`]).
    pub fn is_soulbond_other(&self) -> bool {
        matches!(self.body(), Behavior::Data(effect) if std::ptr::eq(effect, &raw const PAIR_WITH_IT))
    }
}
