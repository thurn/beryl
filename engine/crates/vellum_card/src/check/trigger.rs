//! Trigger shapes supported by the rules engine.

use crate::ability::Ability;
use crate::trigger::{Subject, TriggerEvent};

use super::{Checked, Malformed};

/// A simultaneous zone-change trigger needs a subject that can describe several objects. A
/// counters-put trigger's "one or more" is about the counters, so any subject may have it.
pub(super) const fn check(ability: &Ability) -> Checked {
    let Some(trigger) = ability.trigger() else {
        return Ok(());
    };
    if let TriggerEvent::CountersPut(_) = trigger.event {
        return if trigger.batched && trigger.delayed {
            Err(Malformed::BatchedTrigger)
        } else {
            Ok(())
        };
    }
    if trigger.batched
        && (trigger.delayed
            || !matches!(trigger.subject, Subject::A(_) | Subject::Another(_))
            || !matches!(
                trigger.event,
                TriggerEvent::Dies | TriggerEvent::Leaves | TriggerEvent::PutIntoGraveyard { .. }
            ))
    {
        return Err(Malformed::BatchedTrigger);
    }
    Ok(())
}
