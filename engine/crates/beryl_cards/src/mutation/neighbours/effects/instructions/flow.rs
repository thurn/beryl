//! Neighbouring values of instructions that may be done, or done again.

use beryl_card::{Condition, Effect, Players, Stop};

use super::{Kind, chooser, leak};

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
    for (name, player) in chooser(player) {
        add(
            Kind::EffectPlayers,
            name,
            Effect::Repeat { player, body, stop },
        );
    }
}
