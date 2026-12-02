//! The dungeon cards a game can bring in as its players venture: the definitions of its
//! table whose type is dungeon, numbered from 1 in the table's order. A player's place in a
//! dungeon (`crate::player_marks::DungeonPlace`) names its dungeon by that number.
//!
//! Implements: none. Indexes the game's dungeon definitions for the rules of venturing.

use beryl_card::{CardDef, Subtype, Types, Words};

use super::GameTable;
use crate::ids::CardId;

/// Whether `def` is a dungeon card (see CR 309.1), by its first face's card type.
pub(super) fn is_dungeon(def: &CardDef) -> bool {
    def.faces
        .first()
        .is_some_and(|face| face.types.contains(Types::DUNGEON))
}

impl GameTable {
    /// The game index of dungeon number `number` (from 1), and its definition, if the game
    /// has it. Venturing is rare, so the table keeps no list: this reads its definitions.
    #[cold]
    pub fn dungeon<C: CardId>(&self, number: u8) -> Option<(C, &'static CardDef)> {
        let nth = usize::from(number.checked_sub(1)?);
        self.defs
            .iter()
            .enumerate()
            .filter(|(_, def)| is_dungeon(def))
            .nth(nth)
            .map(|(index, def)| (C::from_index(index), *def))
    }

    /// The number (from 1) of the game's first dungeon with the subtype `quality`, which
    /// "venture into [quality]" brings in (see CR 701.49d), if it has one: Undercity's, for
    /// the initiative.
    #[cold]
    pub fn dungeon_of(&self, quality: Subtype) -> Option<u8> {
        let position = self
            .defs
            .iter()
            .filter(|def| is_dungeon(def))
            .position(|def| def.faces[0].subtypes.read(&Words::NONE).contains(quality))?;
        u8::try_from(position + 1).ok()
    }
}
