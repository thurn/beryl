//! The picks of a graveyard cost that asks for card types among the cards exiled, as
//! Nethergoyf's escape does: which cards the picks may add, and the types they have.

use vellum_engine::card::Types;

use super::{Objects, card};
use crate::prompt::ObjectId;

impl Objects {
    /// The card types among the cards picked and `with`, a card that may be added.
    pub(super) fn types_among(&self, with: Option<ObjectId>) -> Types {
        (self.type_picks.iter())
            .filter(|&&(slot, _)| self.picked.contains(&card(slot)) || with == Some(slot))
            .fold(Types::NONE, |all, &(_, types)| all.union(types))
    }

    /// Whether the engine takes the cards picked and `with` for a cost that asks for card
    /// types. It offers cards from the bottom of the graveyard up, and until the cards taken
    /// have the types asked for, only one that adds a type they lack, so a card that adds
    /// none is taken only after the cards that bring the count to the number asked for.
    pub(super) fn types_taken(&self, with: Option<ObjectId>) -> bool {
        let Some(need) = self.types_need else {
            return true;
        };
        let mut have = Types::NONE;
        for &slot in self.tray.iter().rev() {
            if !(self.picked.contains(&card(slot)) || with == Some(slot)) {
                continue;
            }
            let Some(&(_, types)) = self.type_picks.iter().find(|&&(s, _)| s == slot) else {
                continue;
            };
            if have.0.count_ones() < u32::from(need) && types.minus(have).is_empty() {
                return false;
            }
            have = have.union(types);
        }
        true
    }

    /// The cards not picked that a pick for a card-types cost cannot add (see
    /// [`Objects::types_taken`]).
    pub(super) fn blocked_by_types(&self) -> impl Iterator<Item = ObjectId> + '_ {
        let cards = if self.types_need.is_some() {
            self.tray.as_slice()
        } else {
            &[]
        };
        cards.iter().copied().filter(move |&slot| {
            !self.picked.contains(&card(slot)) && !self.types_taken(Some(slot))
        })
    }
}
