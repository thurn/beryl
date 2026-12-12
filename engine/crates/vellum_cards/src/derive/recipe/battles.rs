//! Reaching a battle's last defense counter: its controller attacks it.

use vellum_card::{CardDef, CounterKind};
use vellum_engine::TurnStep;
use vellum_scenario::P0;

use super::opening::Opening;
use crate::derive::play::Stimulus;
use crate::derive::position::{Place, TURN};
use crate::props;

/// The source, a battle with one defense counter, beside a creature of its controller's that
/// may attack it, through combat: the attack's damage removes the last counter (see CR 120.3h).
pub(super) fn defeat(def: &'static CardDef, place: Place) -> Option<Opening> {
    let mut out = Opening::new(
        def,
        place,
        "attack the source with its last defense counter",
    );
    let setup = &mut out.start.setup.players[P0.index()];
    let mut permanents = setup.permanents.to_vec();
    let permanent = permanents.iter_mut().find(|p| p.card == def.name)?;
    *permanent = permanent.counters(CounterKind::Defense, 1);
    setup.permanents = Vec::leak(permanents);
    out.permanent(P0, props::VANILLA.card);
    out.stimuli
        .push(Stimulus::PassUntil(TURN, TurnStep::EndOfCombat));
    out.stimuli.push(Stimulus::Keep);
    Some(out)
}
