//! Neighbours of an instruction to create tokens: the player who creates them and how many.

use vellum_card::Effect;

use super::super::super::Kind;
use super::super::super::operands::player_count;

pub(super) fn neighbours(effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        Effect::CreateTokens {
            player,
            token,
            count,
        } => player_count(
            player,
            count,
            |player, count| Effect::CreateTokens {
                player,
                token,
                count,
            },
            add,
        ),
        Effect::CreateTappedTokens {
            player,
            token,
            count,
        } => player_count(
            player,
            count,
            |player, count| Effect::CreateTappedTokens {
                player,
                token,
                count,
            },
            add,
        ),
        Effect::CreateAttackingTokens {
            player,
            token,
            count,
            attacking,
        } => player_count(
            player,
            count,
            |player, count| Effect::CreateAttackingTokens {
                player,
                token,
                count,
                attacking,
            },
            add,
        ),
        _ => {}
    }
}
