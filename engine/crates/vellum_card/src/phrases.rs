//! Prelude functions that compose the card vocabulary.

use crate::effect::build::{its_controller, unless_pays};
use crate::{
    Ability, Amount, CardDef, Cost, CostPart, Effect, Filter, KeywordEffect, ManaCost, Players,
    Subtype, SubtypeWord, Supertypes, TargetSpec, Trigger, Types,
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

/// The largest N of [`bolster`].
pub const BOLSTER_MOST: u8 = 10;

/// Bolster's instructions, by N. A const fn cannot make a static of its argument, so each N
/// has its entry here; the entry at 0 is never used.
static BOLSTER: [KeywordEffect; BOLSTER_MOST as usize + 1] = {
    let mut effects = [KeywordEffect::Bolster {
        player: Players::You,
        count: Amount::Fixed(0),
    }; BOLSTER_MOST as usize + 1];
    let mut n: u8 = 1;
    while n <= BOLSTER_MOST {
        effects[n as usize] = KeywordEffect::Bolster {
            player: Players::You,
            count: Amount::Fixed(n),
        };
        n += 1;
    }
    effects
};

/// "Bolster N" ([`KeywordEffect::Bolster`]), as "When this creature enters, bolster 2."
/// (Sandsteppe Scavenger) or "Bolster 4." (Dromoka's Gift) say. N runs from 1 to
/// [`BOLSTER_MOST`]; a larger N fails to build.
pub const fn bolster(n: u8) -> Effect {
    assert!(n >= 1 && n <= BOLSTER_MOST, "bolster runs from 1 to 10");
    Effect::Keyword(&BOLSTER[n as usize])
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

/// When this permanent leaves the battlefield, do `effect`. A card whose one printed ability is
/// "When this creature enters or leaves the battlefield, [effect]" (Keldon Marauders, Aven
/// Riftwatcher) lists `when_enters(effect)` and then `when_leaves(effect).in_paragraph_before()`
/// with the same `&'static Effect`: two triggered abilities behave as the printed one does, and
/// the renderer says them as one sentence.
pub const fn when_leaves(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::LEAVES).effect(effect)
}

/// Whenever this creature attacks, do `effect`.
pub const fn whenever_attacks(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ATTACKS).effect(effect)
}

/// Do `effect` unless the first target's controller pays `mana`.
pub const fn unless_its_controller_pays(effect: &'static Effect, mana: ManaCost) -> Effect {
    unless_pays(effect, its_controller(), mana)
}

/// The search of partner with's trigger ([CR 702.124j]): "target player may search their
/// library for a card named [name], reveal it, put it into their hand, then shuffle." Oracle's
/// reminder text says it shorter: "target player may put [name] into their hand from their
/// library, then shuffle." Pass it to [`partner_with_trigger`] inside
/// `may(target_player(), &partner_with_search(name))`.
///
/// [CR 702.124j]: https://yawgatog.com/resources/magic-rules/#R702124j
pub const fn partner_with_search(name: &'static str) -> Effect {
    Effect::Search {
        player: crate::effect::build::target_player(),
        filter: Filter::Named(name),
        count: Amount::Fixed(1),
        found: crate::Found::RevealToHand,
    }
}

/// Partner with's second ability ([CR 702.124j]): "When this permanent enters, target player
/// may search their library for a card named [name], reveal it, put it into their hand, then
/// shuffle." `effect` is `may(target_player(), &partner_with_search(name))`. The face lists it
/// right after `Ability::commander_keyword(CommanderKeyword::PartnerWith(name))`, whose line
/// says both, as Amy Pond and Pir, Imaginative Rascal do.
///
/// [CR 702.124j]: https://yawgatog.com/resources/magic-rules/#R702124j
pub const fn partner_with_trigger(effect: &'static Effect) -> Ability {
    Ability::triggered(&Trigger::ENTERS)
        .target(&const { TargetSpec::player() })
        .effect(effect)
}
