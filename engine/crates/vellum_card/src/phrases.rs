//! Prelude functions that compose the card vocabulary.

use crate::effect::build::{its_controller, unless_pays};
use crate::{
    Ability, Amount, CardDef, Cost, CostPart, Effect, Filter, ManaCost, Players, Subtype,
    SubtypeWord, Supertypes, TargetSpec, Trigger, Types,
};

/// The creature subtype and the printed 0/0 black Army token for an amass instruction.
#[derive(Clone, Copy, Debug)]
pub struct Army {
    /// The subtype the chosen Army gains if it lacks it.
    pub subtype: SubtypeWord,
    /// The predefined token created when the player controls no Army.
    pub token: &'static CardDef,
}

impl Army {
    /// Pairs a creature subtype with the token that amassing that subtype creates.
    pub const fn new(subtype: Subtype, token: &'static CardDef) -> Self {
        Self {
            subtype: SubtypeWord::new(subtype),
            token,
        }
    }
}

/// Amass the given subtype, putting `n` +1/+1 counters on the Army you choose.
pub const fn amass(army: Army, n: u8) -> Effect {
    Effect::Amass {
        player: Players::You,
        army,
        count: Amount::Fixed(n),
    }
}

/// Matches an instant or sorcery spell or card.
pub const fn instant_or_sorcery() -> Filter {
    Filter::Types(Types::INSTANT.union(Types::SORCERY))
}

/// Matches a creature you control.
pub const fn creature_you_control() -> Filter {
    Filter::All(&[Filter::Types(Types::CREATURE), Filter::Whose(&Players::You)])
}

/// Earthbend's target, "target land you control" (see CR 701.66a), for an ability whose
/// effect is an [`Effect::Earthbend`] of it (Earthbending Lesson, Badgermole Cub).
pub const fn earthbend_target() -> TargetSpec {
    TargetSpec::permanent(Filter::All(&[
        Filter::Types(Types::LAND),
        Filter::Whose(&Players::You),
    ]))
}

/// Matches a nonbasic land (Wasteland, Blood Moon).
pub const fn nonbasic_land() -> Filter {
    Filter::All(&[
        Filter::Types(Types::LAND),
        Filter::Not(&Filter::Supertypes(Supertypes::BASIC)),
    ])
}

/// Tap and sacrifice this permanent to pay the activation cost.
pub const fn tap_and_sacrifice() -> Cost {
    Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE])
}

/// When this permanent enters, do `effect`.
pub const fn when_enters(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ENTERS).effect(effect)
}

/// Whenever this creature attacks, do `effect`.
pub const fn whenever_attacks(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ATTACKS).effect(effect)
}

/// Do `effect` unless the first target's controller pays `mana`.
pub const fn unless_its_controller_pays(effect: &'static Effect, mana: ManaCost) -> Effect {
    unless_pays(effect, its_controller(), mana)
}
