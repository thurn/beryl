//! Keyword abilities of a permanent that a cost paid as it was cast or as it entered decides:
//! blitz, whose permanent has haste and is sacrificed at the next end step, and echo, whose
//! permanent is sacrificed at its controller's next upkeep unless they pay the echo cost. Also
//! the permission to cast a card from a zone using one named casting option, as "You may cast
//! this card from your graveyard using its blitz ability."

use crate::Ability;
use crate::characteristics::Keywords;
use crate::continuous::{LayerSpec, Modification};
use crate::cost::{CastingKind, Cost, OptionKind};
use crate::effect::build::{draw, if_then, sacrifice};
use crate::effect::{Condition, Effect, KeywordEffect, Objects, Players};
use crate::ids::{TurnStep, Zone, ZoneSet};
use crate::mana::ManaCost;
use crate::trigger::Trigger;

use super::{AbilityKind, OfKind};

/// When echo's ability triggers: "at the beginning of your upkeep".
pub(crate) static ECHO_TRIGGER: Trigger = Trigger::step(TurnStep::Upkeep, Players::You);

/// "If this permanent's blitz cost was paid".
static BLITZ_PAID: Condition = Condition::Paid(CastingKind::Blitz);

/// What echo's ability does: "sacrifice it unless you pay [cost]", with the ability's cost.
static ECHO_EFFECT: Effect = Effect::Keyword(&KeywordEffect::Echo);

impl Ability {
    /// Blitz's ability on the battlefield ([CR 702.152a]): "As long as this permanent's blitz
    /// cost was paid, it has haste". The face also lists
    /// [`crate::CastingOption::Blitz`], whose resolution trigger is [`Ability::BLITZ_SACRIFICE`],
    /// and [`Ability::BLITZ_DRAW`]. Tenacious Underdog, Jaxis, the Troublemaker and Riveteers
    /// Requisitioner have it.
    ///
    /// [CR 702.152a]: https://yawgatog.com/resources/magic-rules/#R702152a
    pub const fn blitz() -> Ability {
        Ability::static_ability(&LayerSpec {
            affected: Objects::This,
            condition: Some(Condition::Paid(CastingKind::Blitz)),
            modifications: &[Modification::AddKeywords(Keywords::HASTE)],
        })
    }

    /// Blitz's dies trigger ([CR 702.152a]): "As long as this permanent's blitz cost was paid,
    /// it has ... 'When this permanent is put into a graveyard from the battlefield, draw a
    /// card.'" The rules ask whether the cost was paid of the permanent as it last existed on
    /// the battlefield, so a creature cast for its mana cost draws nothing. It triggers
    /// however the creature dies, the end step's sacrifice included.
    ///
    /// [CR 702.152a]: https://yawgatog.com/resources/magic-rules/#R702152a
    pub const BLITZ_DRAW: Ability = Ability::triggered(&Trigger::DIES)
        .only_if(&BLITZ_PAID)
        .effect(&draw(Players::You, 1));

    /// The delayed ability that a spell cast for its blitz cost creates as it resolves
    /// ([CR 702.152a]): "If this spell's blitz cost was paid, sacrifice the permanent this
    /// spell becomes at the beginning of the next end step". It sacrifices only that object,
    /// and only while it is still on the battlefield (see CR 400.7).
    ///
    /// [CR 702.152a]: https://yawgatog.com/resources/magic-rules/#R702152a
    pub const BLITZ_SACRIFICE: Ability = Ability::triggered(
        &Trigger::step(TurnStep::End, Players::EachPlayer).next(),
    )
    .effect(&if_then(
        Condition::OnBattlefield(Objects::TriggeredOn),
        &sacrifice(Objects::TriggeredOn),
    ));

    /// Echo ([CR 702.30a]): "Echo is a triggered ability. “Echo [cost]” means “At the beginning
    /// of your upkeep, if this permanent came under your control since the beginning of your
    /// last upkeep, sacrifice it unless you pay [cost].”" The ability holds the cost, which its
    /// effect ([`KeywordEffect::Echo`]) reads as it resolves, and the intervening "if" is
    /// [`Condition::EchoDue`]. Avalanche Riders, Deranged Hermit and Karmic Guide have it.
    ///
    /// [CR 702.30a]: https://yawgatog.com/resources/magic-rules/#R70230a
    pub const fn echo(cost: ManaCost) -> Ability {
        Ability {
            of_kind: OfKind::Echo,
            cost: Cost::mana(cost),
            ..Ability::triggered(&ECHO_TRIGGER)
                .only_if(&Condition::EchoDue)
                .effect(&ECHO_EFFECT)
        }
    }

    /// Whether this is echo's ability ([`Ability::echo`]), whatever its cost.
    pub const fn is_echo(&self) -> bool {
        matches!(self.of_kind, OfKind::Echo)
    }

    /// "You may cast this card from your graveyard using its blitz ability": permission to cast
    /// the card from `zone` only with its casting option of kind `option`, paying that option's
    /// cost rather than its mana cost. Tenacious Underdog (blitz), Brokkos, Apex of Forever
    /// (mutate), Detective's Phoenix (bestow) and Timeline Culler (warp) have one.
    pub const fn cast_self_using(zone: Zone, option: OptionKind) -> Ability {
        Ability {
            of_kind: OfKind::CastSelfUsing(zone, option),
            zones: ZoneSet::of(zone),
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// The zone and the casting option of [`Ability::cast_self_using`].
    pub const fn self_cast_using(&self) -> Option<(Zone, OptionKind)> {
        if let OfKind::CastSelfUsing(zone, option) = self.of_kind {
            Some((zone, option))
        } else {
            None
        }
    }
}
