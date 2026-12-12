//! A Siege's intrinsic ability ([`Ability::siege`]), which every face with the subtype Siege
//! lists and no other face does.

use super::{Checked, Malformed};
use crate::ability::Ability;
use crate::characteristics::Subtype;
use crate::definition::Face;

/// How many of `abilities` are [`Ability::siege`].
const fn sieges(abilities: &[Ability]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < abilities.len() {
        if abilities[i].is_siege() {
            n += 1;
        }
        i += 1;
    }
    n
}

/// A face with the subtype Siege lists [`Ability::siege`] once, and a face without it lists
/// none ([`Malformed::Siege`]). See CR 310.12b: "Sieges have the intrinsic ability “When the
/// last defense counter is removed from this permanent, exile it, then you may cast it
/// transformed without paying its mana cost.”"
pub(super) const fn face(face: &Face) -> Checked {
    let siege = face.subtypes.printed().contains(Subtype::Siege);
    if sieges(face.abilities) == siege as usize && sieges(face.grants) == 0 {
        Ok(())
    } else {
        Err(Malformed::Siege)
    }
}
