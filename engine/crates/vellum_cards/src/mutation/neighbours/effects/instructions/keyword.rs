//! Neighbours of the instructions that keywords define ([`KeywordEffect`]).

use vellum_card::{Effect, KeywordEffect};

use super::super::super::operands::{amounts, objects, player_count, players};
use super::super::super::{Kind, leak};

pub(super) fn keyword(effect: KeywordEffect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        KeywordEffect::Bolster { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Keyword(leak(KeywordEffect::Bolster { player, count })),
            add,
        ),
        KeywordEffect::Blight { player, count } => player_count(
            player,
            count,
            |player, count| Effect::Keyword(leak(KeywordEffect::Blight { player, count })),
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
        // Fabricate's neighbours are the N on each side of it.
        KeywordEffect::Fabricate { count, token } => {
            for count in [count.wrapping_sub(1), count.saturating_add(1)] {
                if count <= 5 {
                    let effect = Effect::Keyword(leak(KeywordEffect::Fabricate { count, token }));
                    add(Kind::Amount, format!("fabricate {count}"), effect);
                }
            }
        }
        // Clashing with anyone but an opponent is no card's text, and exploit and echo have no
        // field to change (echo's cost is its ability's). No card has the other two until
        // face-down exile and unearth are built. A pair's set is one of the two that soulbond's
        // builders fix, which no card writes otherwise.
        KeywordEffect::Clash { .. }
        | KeywordEffect::Pair { .. }
        | KeywordEffect::Exploit
        | KeywordEffect::Echo
        | KeywordEffect::ExileFaceDown(_)
        | KeywordEffect::ExiledIfItLeaves(_) => {}
        KeywordEffect::BecomeRenowned(objects_now) => {
            for (name, changed) in objects(objects_now) {
                let changed = KeywordEffect::BecomeRenowned(changed);
                add(Kind::EffectObjects, name, Effect::Keyword(leak(changed)));
            }
        }
        KeywordEffect::BecomeSaddled(objects_now) => {
            for (name, changed) in objects(objects_now) {
                let changed = KeywordEffect::BecomeSaddled(changed);
                add(Kind::EffectObjects, name, Effect::Keyword(leak(changed)));
            }
        }
        KeywordEffect::Populate { player } => {
            for (name, player) in players(player) {
                let changed = KeywordEffect::Populate { player };
                add(Kind::EffectPlayers, name, Effect::Keyword(leak(changed)));
            }
        }
        KeywordEffect::Incubate {
            player,
            count,
            token,
        } => player_count(
            player,
            count,
            |player, count| {
                Effect::Keyword(leak(KeywordEffect::Incubate {
                    player,
                    count,
                    token,
                }))
            },
            add,
        ),
        KeywordEffect::CreateAttached { player, token, to } => {
            for (name, player) in players(player) {
                let changed = KeywordEffect::CreateAttached { player, token, to };
                add(Kind::EffectPlayers, name, Effect::Keyword(leak(changed)));
            }
            for (name, to) in objects(to) {
                let changed = KeywordEffect::CreateAttached { player, token, to };
                add(
                    Kind::EffectObjects,
                    format!("to: {name}"),
                    Effect::Keyword(leak(changed)),
                );
            }
        }
    }
}
