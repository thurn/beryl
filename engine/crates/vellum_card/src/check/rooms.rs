//! The rooms of a dungeon: each leads to rooms of its own face, and only a dungeon has any.

use super::{Checked, Malformed};
use crate::ability::Ability;
use crate::definition::Face;

/// Each room of a dungeon leads to rooms of its own face, and only a dungeon has rooms (see
/// CR 309.4).
pub(super) const fn check_rooms(face: &Face, abilities: &[Ability]) -> Checked {
    let mut i = 0;
    while i < abilities.len() {
        if let Some(room) = abilities[i].room_of() {
            if face.types.0 & crate::Types::DUNGEON.0 == 0 {
                return Err(Malformed::Room);
            }
            let mut next = 0;
            while next < room.leads_to.len() {
                if !has_room(abilities, room.leads_to[next]) {
                    return Err(Malformed::Room);
                }
                next += 1;
            }
        }
        i += 1;
    }
    Ok(())
}

/// Whether one of `abilities` is the room named `name`.
const fn has_room(abilities: &[Ability], name: &str) -> bool {
    let mut i = 0;
    while i < abilities.len() {
        if let Some(room) = abilities[i].room_of()
            && same_name(room.name, name)
        {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether two names are the same, byte for byte. `str`'s `==` is not for a `const fn`.
const fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
