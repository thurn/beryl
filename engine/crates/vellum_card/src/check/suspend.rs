//! Suspend's three abilities: the special action [`Ability::suspend`], then
//! [`crate::SUSPEND_UPKEEP`] and [`crate::SUSPEND_CAST`]. The renderer says all three in the
//! special action's keyword line, so a face that lists the special action lists the other two
//! right after it.

use super::{Checked, Malformed};
use crate::ability::{Ability, Behavior, Timing};
use crate::counter::CounterKind;
use crate::definition::Face;
use crate::effect::Effect;
use crate::ids::Zone;
use crate::trigger::TriggerEvent;

/// Whether each suspend special action of `face` is followed by suspend's two triggered
/// abilities ([`Malformed::Suspend`]).
pub(super) const fn face(face: &Face) -> Checked {
    let abilities = face.abilities;
    let mut i = 0;
    while i < abilities.len() {
        if is_suspend(&abilities[i])
            && !(i + 2 < abilities.len()
                && is_upkeep(&abilities[i + 1])
                && is_last_counter(&abilities[i + 2]))
        {
            return Err(Malformed::Suspend);
        }
        i += 1;
    }
    Ok(())
}

/// Suspend's special action: the only special action that may be taken when its card could be
/// cast.
const fn is_suspend(ability: &Ability) -> bool {
    ability.is_special_action() && matches!(ability.timing(), Timing::AsCastable)
}

/// A triggered ability that works in exile and removes a time counter from its card.
const fn is_upkeep(ability: &Ability) -> bool {
    ability.trigger().is_some()
        && ability.zones().contains(Zone::Exile)
        && matches!(
            ability.body(),
            Behavior::Data(Effect::RemoveCounters {
                kind: CounterKind::Time,
                ..
            })
        )
}

/// A triggered ability that works in exile and triggers as the last time counter is removed.
const fn is_last_counter(ability: &Ability) -> bool {
    ability.zones().contains(Zone::Exile)
        && matches!(
            ability.trigger(),
            Some(trigger) if matches!(trigger.event, TriggerEvent::LastCounterRemoved(CounterKind::Time))
        )
}
