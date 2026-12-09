//! Neighbours of instructions that give a player counters or offer a payment of counters or
//! mana.

use vellum_card::{Effect, ManaCost};

use super::super::super::Kind;
use super::super::super::costs::unsigned;
use super::super::super::operands::{chooser, player_count};

pub(super) fn player_counters(effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        Effect::AddPlayerCounters {
            player,
            kind,
            count,
        } => player_count(
            player,
            count,
            |player, count| Effect::AddPlayerCounters {
                player,
                kind,
                count,
            },
            add,
        ),
        Effect::MayPayCounters {
            player,
            kind,
            count,
        } => {
            for (name, player) in chooser(player) {
                add(
                    Kind::EffectPlayers,
                    name,
                    Effect::MayPayCounters {
                        player,
                        kind,
                        count,
                    },
                );
            }
            for count in unsigned(count) {
                add(
                    Kind::Amount,
                    count.to_string(),
                    Effect::MayPayCounters {
                        player,
                        kind,
                        count,
                    },
                );
            }
        }
        Effect::MayPayAnyCounters { player, kind } => {
            for (name, player) in chooser(player) {
                add(
                    Kind::EffectPlayers,
                    name,
                    Effect::MayPayAnyCounters { player, kind },
                );
            }
        }
        Effect::MayPay { player, cost } => {
            for (name, player) in chooser(player) {
                add(Kind::EffectPlayers, name, Effect::MayPay { player, cost });
            }
            for generic in unsigned(cost.generic) {
                add(
                    Kind::Amount,
                    format!("generic {generic}"),
                    Effect::MayPay {
                        player,
                        cost: ManaCost { generic, ..cost },
                    },
                );
            }
        }
        _ => unreachable!("only instructions about counters on players or optional payments"),
    }
}
