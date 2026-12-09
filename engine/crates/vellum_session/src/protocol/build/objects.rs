//! Per-object subviews: hand costs, combat roles, and counters.

use vellum_engine::state::{AttackTarget, CombatRole, Object};
use vellum_engine::{GameTable, Layout, Observation, SlotId as _};

use super::super::{Combat, CounterView, ObjectId};

pub(super) fn cost_in_hand<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    slot: L::Slot,
) -> Option<String> {
    if obs.object(slot).owner() != Some(obs.viewer()) {
        return None;
    }
    let cost = vellum_engine::cost_in_hand(obs.shown(), t, slot)?;
    Some(vellum_card::render::mana_text(
        cost.map_generic(|n| u32::try_from(n).unwrap_or(u32::MAX)),
    ))
}

/// How the permanent `o` takes part in combat, if it does: which planeswalker an attacker
/// attacks, whether that target has left, and what a blocker blocks.
pub(super) fn combat_view<L: Layout>(o: &Object<L>) -> Option<Combat> {
    match o.combat() {
        CombatRole::Attacking {
            target, blocked, ..
        } => Some(Combat::Attacking {
            planeswalker: match target {
                AttackTarget::Planeswalker(walker) => Some(ObjectId(walker.num())),
                AttackTarget::Player(_) | AttackTarget::Removed => None,
            },
            target_departed: (*target == AttackTarget::Removed).then_some(true),
            blocked: *blocked,
        }),
        CombatRole::Blocking { attackers, .. } => Some(Combat::Blocking {
            attacker: attackers.first().map(ObjectId::of),
        }),
        CombatRole::None => None,
    }
}

pub(super) fn counter_views<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> Vec<CounterView> {
    obs.counters(slot)
        .iter()
        .map(|(kind, count)| CounterView {
            kind: kind.into(),
            count: vellum_engine::Number::to_i64(count),
        })
        .collect()
}
