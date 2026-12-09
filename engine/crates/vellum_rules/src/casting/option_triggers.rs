//! The abilities that a casting option paid for a spell supplies and that trigger as the spell
//! becomes cast, as casualty's copy does.
//!
//! Implements: none. Queues the cast triggers that casting options supply.
//!
//! The casting machine (`steps`) owns CR 601.2i, and each option's own rule is cited where
//! the option defines its ability.

use crate::card::OptionTrigger;
use crate::fixed::Full;
use crate::layout::{Layout, Number as _};
use crate::stack::trigger;
use crate::state::{AbilityRef, PendingTrigger, StackItem, State, TriggerInfo, TriggeredAbility};
use crate::table::GameTable;

/// Puts the ability of each option paid for the spell being cast that triggers on the cast
/// ([`OptionTrigger::Cast`]) among the waiting triggered abilities (see [CR 601.2i]): "Any
/// abilities that trigger when a spell is cast or put onto the stack trigger at this time."
/// The spell is the ability's source, so its effect's "it" is the spell. Read only in a game
/// with an option that supplies an ability (`Capability::CastResolutionTriggers`).
///
/// [CR 601.2i]: https://yawgatog.com/resources/magic-rules/#R6012i
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "the options printed on the face being cast"
)]
pub(super) fn trigger_on_cast<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    let StackItem::Spell {
        object,
        controller,
        card,
        face,
        costs,
    } = super::steps::top(s).item
    else {
        return Ok(());
    };
    if costs.is_empty() {
        return Ok(());
    }
    let options = t.def(card).face(face).casting;
    for index in costs.indices() {
        if !matches!(
            options[index.index()].trigger(),
            Some((OptionTrigger::Cast, _))
        ) {
            continue;
        }
        let pending = PendingTrigger {
            of: AbilityRef {
                source: Some(object),
                card,
                face,
                ability: TriggeredAbility::from_casting(index),
                controller: controller.into(),
            },
            info: TriggerInfo::new(Some(object), controller, L::Count::ZERO),
            words: None,
            batch: Default::default(),
        };
        trigger::enqueue(s, t, pending)?;
    }
    Ok(())
}
