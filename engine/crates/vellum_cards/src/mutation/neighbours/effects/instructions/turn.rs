//! Neighbouring values of instructions that change the turn.

use vellum_card::{AbilityIx, Effect, Players, TimeOfDay};

use super::{Kind, players};

pub(super) fn extra_turn(
    player: Players,
    ability: Option<AbilityIx>,
    add: &mut impl FnMut(Kind, String, Effect),
) {
    for (name, player) in players(player) {
        add(
            Kind::EffectPlayers,
            name,
            Effect::ExtraTurn(player, ability),
        );
    }
    if ability.is_some() {
        add(
            Kind::SequenceStep,
            "omit the turn's delayed trigger".to_owned(),
            Effect::ExtraTurn(player, None),
        );
    }
}

/// The name of the neighbour that omits an instruction which only changes the course of the
/// game or turn: adding a step, restarting the game or ending the turn.
pub(super) fn omission(effect: &Effect) -> String {
    match effect {
        Effect::AdditionalStep(_) => "omit adding the step",
        Effect::RestartGame { .. } => "omit restarting the game",
        _ => "omit ending the turn",
    }
    .to_owned()
}

/// Ventures can be instructed for different players with the same dungeon restriction.
pub(super) fn venture(player: Players, effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    for (name, player) in players(player) {
        let changed = if matches!(effect, Effect::VentureIntoUndercity { .. }) {
            Effect::VentureIntoUndercity { player }
        } else {
            Effect::Venture { player }
        };
        add(Kind::EffectPlayers, name, changed);
    }
}

/// "It becomes day" becomes "it becomes night", and the other way around.
pub(super) fn other_time(time: TimeOfDay, add: &mut impl FnMut(Kind, String, Effect)) {
    let other = match time {
        TimeOfDay::Night => TimeOfDay::Day,
        TimeOfDay::Day | TimeOfDay::Neither => TimeOfDay::Night,
    };
    add(
        Kind::EffectCondition,
        "other time of day".into(),
        Effect::ItBecomes(other),
    );
}
