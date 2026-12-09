//! Neighbours of the instructions that keywords define ([`KeywordEffect`]).

use vellum_card::{Effect, KeywordEffect};

use super::super::super::operands::player_count;
use super::super::super::{Kind, leak};

pub(super) fn keyword(effect: KeywordEffect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        KeywordEffect::Bolster { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Keyword(leak(KeywordEffect::Bolster { player, count })),
            add,
        ),
        // No card has them until face-down exile and unearth are built.
        KeywordEffect::ExileFaceDown(_) | KeywordEffect::ExiledIfItLeaves(_) => {}
    }
}
