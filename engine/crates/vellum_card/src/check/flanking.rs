//! Flanking's two halves: the [`Keywords::FLANKING`] bit, which "a creature without flanking"
//! asks, and the triggered ability [`Ability::flanking`], which does what flanking does. A face
//! or an effect that gives one gives the other.

use super::{Checked, Malformed};
use crate::ability::Ability;
use crate::characteristics::Keywords;
use crate::continuous::Modification;
use crate::definition::Face;

/// Whether one of `abilities` is [`Ability::flanking`].
const fn lists_flanking(abilities: &[Ability]) -> bool {
    let mut i = 0;
    while i < abilities.len() {
        if abilities[i].is_flanking() {
            return true;
        }
        i += 1;
    }
    false
}

/// A face has [`Keywords::FLANKING`] if and only if it lists [`Ability::flanking`]
/// ([`Malformed::Flanking`]).
pub(super) const fn face(face: &Face) -> Checked {
    let bit = face.keywords.0 & Keywords::FLANKING.0 != 0;
    if bit == lists_flanking(face.abilities) {
        Ok(())
    } else {
        Err(Malformed::Flanking)
    }
}

/// A list of modifications that adds [`Keywords::FLANKING`] also grants an
/// [`Ability::flanking`] of `face`'s grants, and one that grants that ability also adds the
/// bit ([`Malformed::FlankingGrant`]).
pub(super) const fn grant(face: &Face, modifications: &[Modification]) -> Checked {
    let mut bit = false;
    let mut ability = false;
    let mut i = 0;
    while i < modifications.len() {
        if let Modification::AddKeywords(keywords) = modifications[i]
            && keywords.0 & Keywords::FLANKING.0 != 0
        {
            bit = true;
        }
        if let Modification::Grant(ix) = modifications[i]
            && ix.index() < face.grants.len()
            && face.grants[ix.index()].is_flanking()
        {
            ability = true;
        }
        i += 1;
    }
    if bit == ability {
        Ok(())
    } else {
        Err(Malformed::FlankingGrant)
    }
}
