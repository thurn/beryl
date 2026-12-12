//! Craft ([`Ability::craft`]): its ability has the shape the rules give it, and its materials
//! ([`CostPart::Materials`]) are paid in no other cost.

use super::{Checked, Malformed};
use crate::ability::Ability;
use crate::cost::CostPart;
use crate::definition::Face;

/// Whether every craft ability of `face` has its shape, and no other ability's cost exiles
/// materials ([`Malformed::Craft`]).
pub(super) const fn face(face: &Face) -> Checked {
    let abilities = face.abilities;
    let mut i = 0;
    while i < abilities.len() {
        let ability = &abilities[i];
        let fits = if ability.is_craft() {
            ability.is_well_formed_craft()
        } else {
            !has_materials(ability)
        };
        if !fits {
            return Err(Malformed::Craft);
        }
        i += 1;
    }
    Ok(())
}

/// Whether the cost of `ability` has a [`CostPart::Materials`].
const fn has_materials(ability: &Ability) -> bool {
    let parts = ability.cost().parts();
    let mut i = 0;
    while i < parts.len() {
        if matches!(parts[i], CostPart::Materials(_)) {
            return true;
        }
        i += 1;
    }
    false
}
