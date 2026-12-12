//! Per-object subviews: hand costs, combat roles, and counters.

use vellum_engine::state::{AttackTarget, CombatRole, Memo, Object};
use vellum_engine::{GameTable, Layout, Observation, SlotId as _};

use super::super::{Combat, CounterView, DesignationView, ObjectId};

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

/// How the permanent `o` takes part in combat, if it does: which planeswalker or battle an
/// attacker attacks, whether that target has left, and what a blocker blocks.
pub(super) fn combat_view<L: Layout>(o: &Object<L>) -> Option<Combat> {
    match o.combat() {
        CombatRole::Attacking {
            target, blocked, ..
        } => Some(Combat::Attacking {
            planeswalker: match target {
                AttackTarget::Planeswalker(walker) | AttackTarget::Battle(walker) => {
                    Some(ObjectId(walker.num()))
                }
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

/// The designations of the permanent in `slot` that the view shows ([`DesignationView`]): a
/// Class's level, from its memo or 1 without one, when `class` says it is a Class, solved,
/// monstrous, prepared, earthbent and a battle's protector; none off the battlefield, as
/// `on_battlefield` says. Designations are public.
pub(super) fn designations<L: Layout>(
    obs: Observation<'_, L>,
    slot: L::Slot,
    on_battlefield: bool,
    class: bool,
) -> Vec<DesignationView> {
    let mut out = Vec::new();
    if !on_battlefield {
        return out;
    }
    let memos = obs.memos(slot);
    if class {
        let level = memos
            .iter()
            .find_map(|memo| match memo {
                Memo::ClassLevel(level) => Some(level),
                _ => None,
            })
            .unwrap_or(1);
        out.push(DesignationView::Level { level });
    }
    if memos.iter().any(|memo| memo == Memo::Solved) {
        out.push(DesignationView::Solved);
    }
    if memos.iter().any(|memo| memo == Memo::Monstrous) {
        out.push(DesignationView::Monstrous);
    }
    if memos.iter().any(|memo| matches!(memo, Memo::Prepared(_))) {
        out.push(DesignationView::Prepared);
    }
    if earthbent(obs, slot) {
        out.push(DesignationView::Earthbent);
    }
    if let Some(protector) = memos.iter().find_map(|memo| match memo {
        Memo::Protector(player) => Some(player),
        _ => None,
    }) {
        out.push(DesignationView::Protector {
            side: super::players::side(obs, protector),
        });
    }
    out
}

/// Whether an earthbend's delayed ability waits for the permanent in `slot` to leave
/// ([CR 701.66a]): "When that land dies or is put into exile, return it to the battlefield
/// tapped under your control." The waiting ability is the only record of it, so a game
/// without earthbend reads an empty list.
///
/// [CR 701.66a]: https://yawgatog.com/resources/magic-rules/#R70166a
fn earthbent<L: Layout>(obs: Observation<'_, L>, slot: L::Slot) -> bool {
    let s = obs.shown();
    let object = s.object_ref(slot);
    s.delayed()
        .iter()
        .any(|d| d.of.ability.is_earthbend() && d.info.object == Some(object))
}
