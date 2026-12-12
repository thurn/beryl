//! Exert as a creature attacks, an optional cost to attack.

use super::{Ability, AbilityKind, OfKind};
use crate::AbilityIx;
use crate::ids::ZoneSet;

impl Ability {
    /// "You may exert this creature as it attacks. When you do, [linked ability]."
    /// ([CR 701.43d]): "'You may exert [this creature] as it attacks' is an optional cost to
    /// attack (see rule 508.1g). Some objects with this static ability have a triggered
    /// ability that triggers 'when you do' printed in the same paragraph. These abilities are
    /// linked." A static ability of the battlefield: as its creature is declared as an
    /// attacker, its controller chooses whether to exert it, so that it doesn't untap during
    /// their next untap step ([CR 701.43a]). `linked` names the face's own "when you do"
    /// ability, written with [`crate::Trigger::REFLEXIVE`], which triggers as the creature is
    /// exerted. Glorybringer, Combat Celebrant, Ahn-Crop Champion and Earthshaker Khenra have
    /// it.
    ///
    /// [CR 701.43a]: https://yawgatog.com/resources/magic-rules/#R70143a
    /// [CR 701.43d]: https://yawgatog.com/resources/magic-rules/#R70143d
    pub const fn exert(linked: Option<AbilityIx>) -> Ability {
        Ability {
            of_kind: OfKind::Exert(linked),
            zones: ZoneSet::BATTLEFIELD,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Of an exert ability ([`Ability::exert`]), its linked "when you do" ability, if it has
    /// one; `None` for any other ability.
    pub const fn exert_linked(&self) -> Option<Option<AbilityIx>> {
        if let OfKind::Exert(linked) = self.of_kind {
            Some(linked)
        } else {
            None
        }
    }

    /// Whether this is an exert ability ([`Ability::exert`]).
    pub const fn is_exert(&self) -> bool {
        matches!(self.of_kind, OfKind::Exert(_))
    }
}
