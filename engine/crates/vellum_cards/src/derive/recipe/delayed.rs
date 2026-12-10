//! The step at which a delayed triggered ability an opening created can next trigger.

use vellum_card::{CardDef, TriggerEvent};
use vellum_engine::{TurnStep, filter::is_for};
use vellum_scenario::Live;

/// Find the next step that could fire a delayed ability the opening actually created.
/// Delays that wait for a game action, such as their source leaving, use that action's
/// recipe instead.
pub(in crate::derive) fn next_delayed_step(live: &Live, def: &CardDef) -> Option<(u16, TurnStep)> {
    let state = live.state();
    let table = live.table();
    let turn = state.turn();
    state
        .delayed()
        .iter()
        .filter_map(|pending| {
            let of = &pending.of;
            let source = table.def(of.card);
            if !std::ptr::eq(source, def) && !def.tokens.iter().any(|&t| std::ptr::eq(source, t)) {
                return None;
            }
            let trigger = of.ability.of_face(source.face(of.face)).trigger()?;
            let matches_step = |step| match trigger.event {
                TriggerEvent::Step(at) => step == at,
                TriggerEvent::MainPhase => {
                    matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain)
                }
                _ => false,
            };
            let matches_player = |player| is_for(&trigger.whose, player, of.controller.seat());
            if pending.turn.is_none_or(|due| due.get() == turn.number())
                && matches_player(turn.active())
                && let Some((step, _)) = state
                    .later_steps(table.format())
                    .find(|&(step, _)| matches_step(step))
            {
                return Some((turn.number(), step));
            }
            let step = table
                .format()
                .turn()
                .iter()
                .copied()
                .find(|&step| matches_step(step))?;
            let next_turn = match pending.turn {
                Some(due) if due.get() > turn.number() => due.get(),
                Some(_) => return None,
                None if matches_player(state.next_turn_player()) => turn.number() + 1,
                None => turn.number() + 2,
            };
            Some((next_turn, step))
        })
        .min()
}
