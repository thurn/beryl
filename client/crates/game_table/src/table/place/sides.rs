//! Every side a table can seat, and each side's library and graveyard, which placement walks
//! side by side.

use vellum_protocol::protocol::{ObjectId, Side};

use super::{MAX_SIDES, side_index};

/// Every side a table can seat, as `zone_members` walks their piles.
pub(super) const EVERY_SIDE: [Option<Side>; MAX_SIDES] = {
    let mut sides = [None; MAX_SIDES];
    let mut index = 0;
    while index < MAX_SIDES {
        #[expect(clippy::cast_possible_truncation, reason = "at most `MAX_SIDES` sides")]
        let seat = index as u8;
        sides[index] = Some(Side::new(seat));
        index += 1;
    }
    sides
};

/// No side's library or graveyard, for a table whose piles are shared.
pub(super) const NO_PILES: [[&[ObjectId]; 2]; MAX_SIDES] = [[&[], &[]]; MAX_SIDES];

/// Each side's library and graveyard, by side, from `players`.
pub(super) fn side_piles<'a>(
    players: impl Iterator<Item = (Side, [&'a [ObjectId]; 2])>,
) -> [[&'a [ObjectId]; 2]; MAX_SIDES] {
    let mut piles = NO_PILES;
    for (side, pair) in players {
        piles[side_index(side)] = pair;
    }
    piles
}
