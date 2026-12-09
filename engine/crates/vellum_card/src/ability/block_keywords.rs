//! Keyword abilities that trigger on blocking pairs: flanking and bushido N.

use crate::characteristics::{Keywords, Types};
use crate::continuous::{Duration, Modification};
use crate::effect::{Effect, Objects};
use crate::filter::Filter;
use crate::trigger::{Subject, Trigger, TriggerEvent};

use super::{Ability, AbilityKind, Behavior};

/// "A creature without flanking": the creature a flanking trigger is about (CR 702.25a).
const WITHOUT_FLANKING: Filter = Filter::All(&[
    Filter::Types(Types::CREATURE),
    Filter::Not(&Filter::Keywords(Keywords::FLANKING)),
]);

/// "Whenever this creature becomes blocked by a creature without flanking" (CR 702.25a).
static FLANKING_TRIGGER: Trigger = Trigger::of(
    TriggerEvent::BecomesBlocked {
        by: Some(&WITHOUT_FLANKING),
    },
    Subject::This,
);

/// "The blocking creature gets -1/-1 until end of turn" (CR 702.25a).
static FLANKING_PENALTY: Effect = Effect::Modify {
    objects: Objects::TriggeredOn,
    modifications: &[Modification::ModifyPt(-1, -1)],
    duration: Duration::EndOfTurn,
};

/// "Whenever this creature blocks or becomes blocked" (CR 702.45a).
static BLOCKS_OR_BLOCKED: Trigger = Trigger::of(
    TriggerEvent::BlocksOrBecomesBlocked { by: None },
    Subject::This,
);

/// The largest N of [`Ability::bushido`]: no printed card's is above 3.
pub const BUSHIDO_MOST: u8 = 15;

/// Bushido's "+N/+N", by N. An effect holds its modifications by reference, and a `const fn`
/// cannot make a reference to a value it builds from an argument, so each N has its entry
/// here; the entry at 0 is never used.
static BUSHIDO_BONUS: [[Modification; 1]; BUSHIDO_MOST as usize + 1] = {
    let mut bonuses = [[Modification::ModifyPt(0, 0)]; BUSHIDO_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= BUSHIDO_MOST {
        bonuses[n as usize] = [Modification::ModifyPt(n.cast_signed(), n.cast_signed())];
        n += 1;
    }
    bonuses
};

/// Bushido's effects by N, "it gets +N/+N until end of turn" (CR 702.45a), as annihilator's
/// are held; the entry at 0 is never used.
static BUSHIDO: [Effect; BUSHIDO_MOST as usize + 1] = {
    let mut effects = [Effect::Modify {
        objects: Objects::This,
        modifications: &BUSHIDO_BONUS[0],
        duration: Duration::EndOfTurn,
    }; BUSHIDO_MOST as usize + 1];
    let mut n = 1;
    while n <= BUSHIDO_MOST as usize {
        effects[n] = Effect::Modify {
            objects: Objects::This,
            modifications: &BUSHIDO_BONUS[n],
            duration: Duration::EndOfTurn,
        };
        n += 1;
    }
    effects
};

impl Ability {
    /// Flanking ([CR 702.25a]): "Flanking is a triggered ability that triggers during the
    /// declare blockers step. ... 'Flanking' means 'Whenever this creature becomes blocked by
    /// a creature without flanking, the blocking creature gets -1/-1 until end of turn.'"
    /// Each instance triggers separately ([CR 702.25b]). A face with this ability also has
    /// [`Keywords::FLANKING`], which "a creature without flanking" asks, and a grant of
    /// flanking gives both (the definition check holds both). Benalish Cavalry and Zhalfirin
    /// Knight have it; Jabari's Banner grants it.
    ///
    /// [CR 702.25a]: https://yawgatog.com/resources/magic-rules/#R70225a
    /// [CR 702.25b]: https://yawgatog.com/resources/magic-rules/#R70225b
    pub const fn flanking() -> Ability {
        Ability::triggered(&FLANKING_TRIGGER).effect(&FLANKING_PENALTY)
    }

    /// Bushido N ([CR 702.45a]): "'Bushido N' means 'Whenever this creature blocks or becomes
    /// blocked, it gets +N/+N until end of turn.'" Each instance triggers separately
    /// ([CR 702.45b]). Samurai of the Pale Curtain and Devoted Retainer have it.
    ///
    /// # Panics
    ///
    /// If `n` is 0 or above [`BUSHIDO_MOST`].
    ///
    /// [CR 702.45a]: https://yawgatog.com/resources/magic-rules/#R70245a
    /// [CR 702.45b]: https://yawgatog.com/resources/magic-rules/#R70245b
    pub const fn bushido(n: u8) -> Ability {
        assert!(n >= 1 && n <= BUSHIDO_MOST, "bushido runs from 1 to 15");
        Ability::triggered(&BLOCKS_OR_BLOCKED).effect(&BUSHIDO[n as usize])
    }

    /// Whether this is [`Ability::flanking`]: its trigger and its effect are flanking's.
    pub const fn is_flanking(&self) -> bool {
        if !matches!(self.kind(), AbilityKind::Triggered) {
            return false;
        }
        match (self.trigger(), self.body()) {
            (
                Some(Trigger {
                    event:
                        TriggerEvent::BecomesBlocked {
                            by:
                                Some(Filter::All(
                                    [
                                        Filter::Types(types),
                                        Filter::Not(Filter::Keywords(keywords)),
                                    ],
                                )),
                        },
                    subject: Subject::This,
                    ..
                }),
                Behavior::Data(Effect::Modify {
                    objects: Objects::TriggeredOn,
                    modifications: [Modification::ModifyPt(-1, -1)],
                    duration: Duration::EndOfTurn,
                }),
            ) => types.0 == Types::CREATURE.0 && keywords.0 == Keywords::FLANKING.0,
            _ => false,
        }
    }

    /// N, when this is [`Ability::bushido`]: "Whenever this creature blocks or becomes
    /// blocked, it gets +N/+N until end of turn."
    pub const fn bushido_n(&self) -> Option<u8> {
        if !matches!(self.kind(), AbilityKind::Triggered) {
            return None;
        }
        match (self.trigger(), self.body()) {
            (
                Some(Trigger {
                    event: TriggerEvent::BlocksOrBecomesBlocked { by: None },
                    subject: Subject::This,
                    ..
                }),
                Behavior::Data(Effect::Modify {
                    objects: Objects::This,
                    modifications: [Modification::ModifyPt(power, toughness)],
                    duration: Duration::EndOfTurn,
                }),
            ) if *power == *toughness && *power >= 1 && *power <= BUSHIDO_MOST.cast_signed() => {
                Some(power.cast_unsigned())
            }
            _ => None,
        }
    }
}
