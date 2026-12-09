//! Trigger shapes supported by the rules engine.

use crate::ability::Ability;
use crate::trigger::{Subject, TriggerEvent};

use super::{Checked, Malformed};

/// A simultaneous zone-change trigger needs a subject that can describe several objects.
pub(super) const fn check(ability: &Ability) -> Checked {
    let Some(trigger) = ability.trigger() else {
        return Ok(());
    };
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
