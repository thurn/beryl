//! Neighbours of an instruction to sacrifice a number of permanents of a player's choice.

use vellum_card::Effect;

use super::super::super::Kind;
use super::super::super::operands::{chooser, player_count, players};

pub(super) fn neighbours(effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    if let Effect::SacrificeChosen {
        player,
        filter,
        count,
        distinct_types,
        other,
    } = effect
    {
        let build = |player, count| Effect::SacrificeChosen {
            player,
            filter,
            count,
            distinct_types,
            other,
        };
        if distinct_types.is_empty() {
            player_count(player, count, build, add);
        } else {
            // The count is fixed by the number of distinct types.
            for (name, player) in players(player) {
                add(Kind::EffectPlayers, name, build(player, count));
            }
        }
    }
    if let Effect::KeepByTypeSacrificeRest {
        players,
        among,
        types,
    } = effect
    {
        for (name, players) in chooser(players) {
            add(
                Kind::EffectPlayers,
                name,
                Effect::KeepByTypeSacrificeRest {
                    players,
                    among,
                    types,
                },
            );
        }
    }
}
