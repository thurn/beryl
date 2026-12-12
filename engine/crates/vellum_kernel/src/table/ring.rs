//! The Ring's emblems a game can give its players as the Ring tempts them: the four
//! definitions of `vellum_card`'s [`THE_RING`], one for each number of temptations, found
//! among the table's definitions. A player's level is which of them they hold.
//!
//! Implements: none. Indexes the game's Ring emblems for the rules of the Ring tempting you.

use vellum_card::CardDef;
use vellum_card::designations::THE_RING;

use super::GameTable;
use crate::ids::CardId;

impl GameTable {
    /// The game index of the Ring's emblem of level `level` (1 to 4), and its definition, if
    /// the game has it: a card that makes the Ring tempt a player lists all four among what
    /// it creates. Tempting is rare, so the table keeps no list: this reads its definitions.
    #[cold]
    pub fn ring_level<C: CardId>(&self, level: u8) -> Option<(C, &'static CardDef)> {
        let def = THE_RING.get(usize::from(level.checked_sub(1)?))?;
        Some((self.index_of(def)?, def))
    }

    /// The level (1 to 4) of the Ring's emblem that is the game's card `card`, or `None` for
    /// any other card.
    #[inline]
    pub fn ring_level_of<C: CardId>(&self, card: C) -> Option<u8> {
        let def = self.defs[card.index()];
        (THE_RING.iter().zip(1..)).find_map(|(level, n)| std::ptr::eq(def, level).then_some(n))
    }
}
