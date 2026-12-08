//! Neighbours of an instruction to sacrifice a number of permanents of a player's choice.

use beryl_card::Effect;

use super::super::super::Kind;
use super::super::super::operands::player_count;

pub(super) fn neighbours(effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    if let Effect::SacrificeChosen {
        player,
        filter,
        count,
        distinct_types,
    } = effect
    {
        let build = |player, count| Effect::SacrificeChosen {
            player,
            filter,
            count,
            distinct_types,
        };
        player_count(player, count, build, add);
    }
}
