//! Neighbours of the instructions that keywords define ([`KeywordEffect`]).

use vellum_card::{Effect, KeywordEffect};

use super::super::super::operands::{amounts, player_count, players};
use super::super::super::{Kind, leak};

pub(super) fn keyword(effect: KeywordEffect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        KeywordEffect::Bolster { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Keyword(leak(KeywordEffect::Bolster { player, count })),
            add,
        ),
        KeywordEffect::Connive { objects, count } => {
            for (name, count) in amounts(count) {
                let changed = KeywordEffect::Connive { objects, count };
                add(Kind::Amount, name, Effect::Keyword(leak(changed)));
            }
        }
        KeywordEffect::Learn(player) => {
            for (name, player) in players(player) {
                let changed = KeywordEffect::Learn(player);
                add(Kind::EffectPlayers, name, Effect::Keyword(leak(changed)));
            }
        }
        // Clashing with anyone but an opponent is no card's text. No card has the other two
        // until face-down exile and unearth are built.
        KeywordEffect::Clash { .. }
        | KeywordEffect::ExileFaceDown(_)
        | KeywordEffect::ExiledIfItLeaves(_) => {}
    }
}
