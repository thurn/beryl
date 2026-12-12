//! Craft's activated ability ([CR 702.167a]): "Craft represents an activated ability. It is
//! written as “Craft with [materials] [cost],” where [materials] is a description of one or
//! more objects. It means “[Cost], Exile this permanent, Exile [materials] from among
//! permanents you control and/or cards in your graveyard: Return this card to the battlefield
//! transformed under its owner’s control. Activate only as a sorcery.”"
//!
//! [CR 702.167a]: https://yawgatog.com/resources/magic-rules/#R702167a

use crate::cost::{Chosen, Cost, CostAction, CostPart};
use crate::effect::{Effect, Objects};

use super::{Ability, Behavior, OfKind, Timing};

/// Craft's effect: "Return this card to the battlefield transformed under its owner's
/// control." The card was exiled to pay the cost, and the ability finds it there (see
/// [CR 400.7j](https://yawgatog.com/resources/magic-rules/#R4007j)): "If the cost of a spell or
/// ability causes an object to move to a public zone, that spell or ability’s effects can find
/// that object."
const RETURN_THIS_TRANSFORMED: Effect = Effect::ReturnTransformed {
    cards: Objects::This,
    under: None,
};

impl CostPart {
    /// The parts of a craft cost after its mana (CR 702.167a): "Exile this permanent, Exile
    /// [materials] from among permanents you control and/or cards in your graveyard". A card
    /// writes `Cost::of(mana, &CostPart::craft(Chosen::materials(filter, measure)))` for
    /// [`Ability::craft`].
    pub const fn craft(materials: Chosen) -> [CostPart; 2] {
        [
            CostPart::This(CostAction::Exile),
            CostPart::Materials(materials),
        ]
    }
}

impl Ability {
    /// Craft (CR 702.167a), with `cost` its mana and [`CostPart::craft`]'s parts: "[Cost],
    /// Exile this permanent, Exile [materials]: Return this card to the battlefield transformed
    /// under its owner's control. Activate only as a sorcery." Tithing Blade's "Craft with
    /// creature {4}{B}", Jade Seedstones' "Craft with three creatures {5}{G}{G}" and Altar of
    /// the Wretched's "Craft with one or more creatures {2}{B}{B}".
    pub const fn craft(cost: Cost) -> Ability {
        Ability {
            of_kind: OfKind::Craft,
            ..Ability::activated(cost)
                .effect(&RETURN_THIS_TRANSFORMED)
                .as_a_sorcery()
        }
    }

    /// Whether this is a craft ability ([`Ability::craft`]).
    pub const fn is_craft(&self) -> bool {
        matches!(self.of_kind, OfKind::Craft)
    }

    /// The materials of a craft ability: the objects its cost exiles besides its own.
    pub const fn craft_materials(&self) -> Option<&'static Chosen> {
        if !self.is_craft() {
            return None;
        }
        match self.cost.parts() {
            [
                CostPart::This(CostAction::Exile),
                CostPart::Materials(chosen),
            ] => Some(chosen),
            _ => None,
        }
    }

    /// Whether a craft ability has the shape [`Ability::craft`] gives it: an activated ability
    /// as a sorcery, whose cost is mana and [`CostPart::craft`]'s parts and whose effect returns
    /// its card transformed.
    pub(crate) const fn is_well_formed_craft(&self) -> bool {
        self.craft_materials().is_some()
            && matches!(self.timing, Timing::Sorcery)
            && matches!(
                self.body,
                Behavior::Data(Effect::ReturnTransformed {
                    cards: Objects::This,
                    under: None,
                })
            )
    }
}
