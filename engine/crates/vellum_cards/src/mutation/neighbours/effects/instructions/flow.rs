//! Neighbouring values of instructions that may be done, or done again.

use vellum_card::{AbilityIx, Amount, Condition, DieResult, Effect, Objects, Players, Stop};

use super::{Kind, amounts, chooser, leak, leak_slice, objects, players};

/// An [`Effect::May`]'s neighbours: the effect done without the choice, and another player to
/// choose.
pub(super) fn may(
    player: Players,
    effect: &'static Effect,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    add(Kind::May, "without the may".to_owned(), *effect);
    for (name, player) in chooser(player) {
        add(Kind::EffectPlayers, name, Effect::May { player, effect });
    }
}

/// An [`Effect::Repeat`]'s neighbours: the body once, as though the process were never
/// repeated; the condition that keeps it going negated; and another player to ask.
pub(super) fn repeat(
    player: Players,
    body: &'static Effect,
    stop: Stop,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    add(Kind::May, "without the repeat".to_owned(), *body);
    // Negating a repeat-with-action condition can make it hold when an empty library
    // makes both the body and the action impossible.
    if let Stop::Unless(condition) = stop {
        let negated = match *condition {
            Condition::Not(inner) => inner,
            _ => leak(Condition::Not(condition)),
        };
        let stop = Stop::Unless(negated);
        add(
            Kind::EffectCondition,
            "condition negated".to_owned(),
            Effect::Repeat { player, body, stop },
        );
    }
    if matches!(stop, Stop::PlayerChooses) {
        for (name, player) in chooser(player) {
            add(
                Kind::EffectPlayers,
                name,
                Effect::Repeat { player, body, stop },
            );
        }
    }
}

/// An [`Effect::ForEachPlayer`]'s neighbours: the effect done for other players.
pub(super) fn for_each_player(
    who: Players,
    effect: &'static Effect,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    for (name, players) in players(who) {
        add(
            Kind::EffectPlayers,
            name,
            Effect::ForEachPlayer { players, effect },
        );
    }
}

/// An [`Effect::ForEachObject`]'s neighbours: the effect done for other objects.
pub(super) fn for_each_object(
    which: Objects,
    effect: &'static Effect,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    for (name, objects) in objects(which) {
        add(
            Kind::EffectObjects,
            name,
            Effect::ForEachObject { objects, effect },
        );
    }
}

/// An [`Effect::Reflexive`]'s neighbours: its condition negated, and another number carried.
/// The reflexive ability's own neighbours are that ability's.
pub(super) fn reflexive(
    condition: Option<Condition>,
    ability: AbilityIx,
    carrying: Option<&'static Amount>,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    if let Some(condition) = condition {
        let negated = match condition {
            Condition::Not(inner) => *inner,
            _ => Condition::Not(leak(condition)),
        };
        let condition = Some(negated);
        add(
            Kind::EffectCondition,
            "condition negated".to_owned(),
            Effect::Reflexive {
                condition,
                ability,
                carrying,
            },
        );
    }
    for (name, amount) in carrying.map(|a| amounts(*a)).unwrap_or_default() {
        let carrying = Some(leak(amount));
        add(
            Kind::Amount,
            name,
            Effect::Reflexive {
                condition,
                ability,
                carrying,
            },
        );
    }
}

/// An [`Effect::RollDie`]'s neighbours: each boundary between two rows of its results table
/// moved one result up or down, where both rows keep a result.
pub(super) fn roll_die(
    player: &'static Players,
    sides: u8,
    results: &'static [DieResult],
    add: &mut impl FnMut(Kind, String, Effect),
) {
    for i in 1..results.len() {
        let (below, above) = (results[i - 1], results[i]);
        for (name, boundary) in [("up", above.low + 1), ("down", above.low - 1)] {
            if boundary <= below.low || boundary > above.high {
                continue;
            }
            let mut rows = results.to_vec();
            rows[i - 1].high = boundary - 1;
            rows[i].low = boundary;
            add(
                Kind::EffectCondition,
                format!("row {i} starts one {name}"),
                Effect::RollDie(vellum_card::Roll {
                    player,
                    sides,
                    results: leak_slice(rows),
                }),
            );
        }
    }
}
