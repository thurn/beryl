//! Neighbours of an instruction to create tokens: the player who creates them, how many, and
//! for X/X tokens their size.

use vellum_card::Effect;

use super::super::super::Kind;
use super::super::super::leak;
use super::super::super::operands::{amounts, player_count};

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
        Effect::CreateSizedTokens(sized) => {
            player_count(
                sized.player,
                sized.count,
                |player, count| {
                    Effect::CreateSizedTokens(leak(vellum_card::SizedTokens {
                        player,
                        count,
                        ..*sized
                    }))
                },
                add,
            );
            for (name, size) in amounts(sized.size) {
                let sized = leak(vellum_card::SizedTokens { size, ..*sized });
                add(Kind::Amount, name, Effect::CreateSizedTokens(sized));
            }
        }
        _ => {}
    }
}
