//! Activating an ability (CR 602.2a): it is put on the stack and the casting machine starts.
//!
//! Implements: none. Starts the casting machine for an activated ability.

use crate::card::ObjectAbility;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::state::{
    AbilityRef, CastKind, CastStep, Casting, StackEntry, StackItem, State, Tracker, Zone,
};
use crate::table::{Capability, GameTable};

use super::super::costs::locked_activation_reduction;
use super::super::parts;
use super::super::phyrexian;
use super::super::timing::activated;
use super::advance;

/// Begins activating an ability: puts it on the stack and starts the machine.
///
/// [CR 602.2a](https://yawgatog.com/resources/magic-rules/#R6022a): "If an activated ability
/// is being activated from a hidden zone, the card that has that ability is revealed".
/// "That ability is created
/// on the stack as an object that's not a card. It becomes the topmost object on the stack.
/// ... Its controller is the player who activated the ability."
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
pub(crate) fn begin_activate<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
    ability: ObjectAbility,
) -> Result<(), Full> {
    let slot = crate::zones::tokens::stack::split_one(s, slot)?;
    let (source, index) = activated(s, t, slot, ability).expect("an ability offered");
    let a = source.face(t).ability(index);
    let (card, face) = source.record(t);
    if a.limit() != crate::card::Limit::None && t.can(Capability::AbilityUsedThisTurn) {
        s.mark_limited_use(slot, a.limit(), index.number())?;
    }
    if a.is_loyalty()
        && let Some(permanent) = s.permanent_at(slot)
    {
        s.track(t, Tracker::LoyaltyActivated, permanent);
    }
    // A special action is no activated ability, and foretell exiles its card unseen.
    if s.object(slot).zone() == Zone::Hand && !a.is_special_action() {
        parts::reveal_activation_source(s, sink, player, slot);
    }
    let words = s.ability_words(slot, ability);
    let captured = s.capture_ability_words(words)?;
    s.put_on_stack_with_words(
        sink,
        StackEntry::new(StackItem::Activated {
            of: AbilityRef {
                source: Some(s.object_ref(slot)),
                card,
                face,
                ability: index,
                controller: player.into(),
            },
            modes: vellum_card::ModePicks::default(),
            paid: None,
        }),
        Some(captured),
    )?;
    let step = if a.cost().mana.x > 0 {
        CastStep::X
    } else if t.can(Capability::Phyrexian) && a.cost().mana.phyrexian() > 0 {
        CastStep::Phyrexian
    } else if a.modes().is_some() {
        // A modal ability's modes are chosen before its targets (see CR 700.2a).
        crate::casting::modal::first(s, t, crate::casting::steps::top(s))
    } else {
        CastStep::TargetCount
    };
    let mut c = Casting::new(player, CastKind::Activation, step);
    if t.can(Capability::AbilityCostReduction) {
        c.activation_reduction = locked_activation_reduction(s, t, player, slot, a)?;
    }
    if matches!(c.step, CastStep::Phyrexian) {
        phyrexian::settle(s, t, &mut c)?;
    }
    advance(s, t, sink, c)
}
