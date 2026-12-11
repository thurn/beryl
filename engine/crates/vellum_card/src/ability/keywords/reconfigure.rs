//! Reconfigure's two activated abilities ([CR 702.151a]): "Reconfigure represents two
//! activated abilities. Reconfigure [cost] means “[Cost]: Attach this permanent to another
//! target creature you control. Activate only as a sorcery” and “[Cost]: Unattach this
//! permanent. Activate only if this permanent is attached to a creature and only as a
//! sorcery.”" The rules make the Equipment stop being a creature while it is attached
//! (CR 702.151b), not these abilities, so that effect goes on if it loses them.
//!
//! [CR 702.151a]: https://yawgatog.com/resources/magic-rules/#R702151a

use crate::characteristics::Types;
use crate::cost::Cost;
use crate::effect::{Condition, Effect, Objects};
use crate::filter::Filter;
use crate::mana::ManaCost;
use crate::phrases::creature_you_control;
use crate::target::{TargetKind, TargetSpec};

use super::{ATTACH_TO_TARGET, Ability, Behavior, OfKind, Timing};

/// Reconfigure's target: "another target creature you control".
const RECONFIGURE_TARGET: [TargetSpec; 1] =
    [TargetSpec::one(TargetKind::Permanent, creature_you_control()).other()];

/// The second ability's effect: "Unattach this permanent."
const UNATTACH_THIS: Effect = Effect::Unattach(Objects::This);

/// The second ability's condition: "Activate only if this permanent is attached to a
/// creature."
const ATTACHED_TO_A_CREATURE: Condition =
    Condition::Is(Objects::AttachedTo, Filter::Types(Types::CREATURE));

impl Ability {
    /// Reconfigure's first ability (CR 702.151a): "[Cost]: Attach this permanent to another
    /// target creature you control. Activate only as a sorcery". A card lists it right before
    /// [`Ability::reconfigure_unattach`] with the same cost, and the keyword line says both.
    /// Lion Sash, Lizard Blades, Rabbit Battery and The Reality Chip have reconfigure.
    pub const fn reconfigure_attach(mana: ManaCost) -> Ability {
        Ability {
            of_kind: OfKind::Reconfigure,
            ..Ability::activated(Cost::mana(mana))
                .targeting(&RECONFIGURE_TARGET)
                .effect(&ATTACH_TO_TARGET)
                .as_a_sorcery()
        }
    }

    /// Reconfigure's second ability (CR 702.151a): "[Cost]: Unattach this permanent. Activate
    /// only if this permanent is attached to a creature and only as a sorcery." Lion Sash and
    /// Leech Gauntlet have it.
    pub const fn reconfigure_unattach(mana: ManaCost) -> Ability {
        Ability {
            of_kind: OfKind::Reconfigure,
            ..Ability::activated(Cost::mana(mana))
                .effect(&UNATTACH_THIS)
                .as_a_sorcery()
                .only_if(&ATTACHED_TO_A_CREATURE)
        }
    }

    /// Whether this is one of reconfigure's two abilities, which are not equip abilities, as
    /// Lion Sash's ruling says for cards such as Fighter Class.
    pub const fn is_reconfigure(&self) -> bool {
        matches!(self.of_kind, OfKind::Reconfigure)
    }

    /// Whether this is reconfigure's second ability, "Unattach this permanent", which the
    /// keyword line of the first says.
    pub const fn is_reconfigure_unattach(&self) -> bool {
        self.is_reconfigure() && matches!(self.body, Behavior::Data(Effect::Unattach(_)))
    }

    /// Whether this is an equip ability ([CR 702.6a]): "'Equip [cost]' means '[Cost]: Attach
    /// this permanent to target creature you control. Activate only as a sorcery.'" Reconfigure's
    /// first ability attaches its permanent too, but is not one.
    ///
    /// [CR 702.6a]: https://yawgatog.com/resources/magic-rules/#R7026a
    pub const fn is_equip(&self) -> bool {
        matches!(
            self.body,
            Behavior::Data(Effect::Attach {
                objects: Objects::This,
                to: Objects::Target(_),
            })
        ) && matches!(self.timing, Timing::Sorcery)
            && self.cost.parts().is_empty()
            && !self.is_reconfigure()
    }
}
