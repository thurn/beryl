//! Keyword abilities that trigger on a declaration of attackers: exalted and battle cry.

use crate::characteristics::Types;
use crate::continuous::{Duration, Modification};
use crate::effect::{Effect, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::phrases::creature_you_control;
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::{Ability, AbilityKind, Behavior};

/// Exalted's trigger: "Whenever a creature you control attacks alone" (CR 702.83a).
static EXALTED_TRIGGER: Trigger =
    Trigger::attacks_alone(Subject::A(creature_you_control()), Players::You);

/// Exalted's effect: "that creature gets +1/+1 until end of turn" (CR 702.83a).
static EXALTED_BONUS: Effect = Effect::Modify {
    objects: Objects::TriggeredOn,
    modifications: &[Modification::ModifyPt(1, 1)],
    duration: Duration::EndOfTurn,
};

/// The creatures battle cry pumps, before "other" leaves out its source.
const ATTACKING_CREATURES: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::All(&[Filter::Types(Types::CREATURE), Filter::Attacking]),
};

/// Battle cry's effect: "each other attacking creature gets +1/+0 until end of turn"
/// (CR 702.91a).
static BATTLE_CRY_BONUS: Effect = Effect::Modify {
    objects: Objects::Other(&ATTACKING_CREATURES),
    modifications: &[Modification::ModifyPt(1, 0)],
    duration: Duration::EndOfTurn,
};

impl Ability {
    /// Exalted ([CR 702.83a]): "'Exalted' means 'Whenever a creature you control attacks
    /// alone, that creature gets +1/+1 until end of turn.'" A creature "attacks alone" if
    /// it's the only creature declared as an attacker in a given combat phase
    /// ([CR 702.83b]), so an additional combat phase can trigger it again. Each instance
    /// triggers separately, which a face with two gets by listing it twice. Noble Hierarch,
    /// Ignoble Hierarch, Rafiq of the Many and Sublime Archangel have it.
    ///
    /// [CR 702.83a]: https://yawgatog.com/resources/magic-rules/#R70283a
    /// [CR 702.83b]: https://yawgatog.com/resources/magic-rules/#R70283b
    pub const fn exalted() -> Ability {
        Ability::triggered(&EXALTED_TRIGGER).effect(&EXALTED_BONUS)
    }

    /// Battle cry ([CR 702.91a]): "'Battle cry' means 'Whenever this creature attacks, each
    /// other attacking creature gets +1/+0 until end of turn.'" Multiple instances trigger
    /// separately ([CR 702.91b]). Hero of Bladehold, Sanguine Evangelist, Signal Pest and
    /// Goblin Wardriver have it.
    ///
    /// [CR 702.91a]: https://yawgatog.com/resources/magic-rules/#R70291a
    /// [CR 702.91b]: https://yawgatog.com/resources/magic-rules/#R70291b
    pub const fn battle_cry() -> Ability {
        Ability::triggered(&Trigger::ATTACKS).effect(&BATTLE_CRY_BONUS)
    }

    /// Whether this is [`Ability::exalted`]: its trigger is exalted's and its effect
    /// exalted's.
    pub fn is_exalted(&self) -> bool {
        matches!(self.kind(), AbilityKind::Triggered)
            && self
                .trigger()
                .is_some_and(|trigger| std::ptr::eq(trigger, &raw const EXALTED_TRIGGER))
            && matches!(self.body(), Behavior::Data(effect)
                if std::ptr::eq(effect, &raw const EXALTED_BONUS))
    }

    /// Whether this is [`Ability::battle_cry`]: "whenever this creature attacks" with battle
    /// cry's effect.
    pub fn is_battle_cry(&self) -> bool {
        matches!(self.kind(), AbilityKind::Triggered)
            && self
                .trigger()
                .is_some_and(|trigger| trigger.is_this(TriggerEvent::Attacks))
            && matches!(self.body(), Behavior::Data(effect)
                if std::ptr::eq(effect, &raw const BATTLE_CRY_BONUS))
    }
}
