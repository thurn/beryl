//! How many times a trigger triggers on one event: once, or once for each occurrence the
//! event holds.
//!
//! Implements: none. The trigger module declares the rule of occurrences (CR 603.2).

use super::draw;
use crate::card::Trigger;
use crate::layout::Layout;
use crate::replacement::event::Event;
use crate::state::State;

/// How many times a trigger that fires on `e` triggers: for a draw event, as many as the cards it
/// matches ([`draw::times`]) ([CR 603.2c]): "An ability triggers only once each time its trigger
/// event occurs. However, it can trigger repeatedly if one event contains multiple occurrences."
///
/// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
pub(super) fn times<L: Layout>(s: &State<L>, trigger: &Trigger, e: &Event<L>) -> u8 {
    match *e {
        Event::Draw { player, cards } => draw::times(
            s,
            trigger,
            player,
            beryl_kernel::UnsignedNumber::to_u8_saturating(cards),
        ),
        Event::ZoneChange { .. }
        | Event::Damage { .. }
        | Event::DrawCard { .. }
        | Event::Scry { .. }
        | Event::Surveil { .. }
        | Event::TopOrBottom { .. }
        | Event::ValueChosen { .. }
        | Event::PermanentAffected { .. }
        | Event::Attached { .. }
        | Event::LibraryShuffled { .. }
        | Event::LibraryCardPlacedOnTop { .. }
        | Event::Reveal { .. }
        | Event::LookedAt(_)
        | Event::LifeGain { .. }
        | Event::LifeLoss { .. }
        | Event::CountersAdded { .. }
        | Event::CountersRemoved { .. }
        | Event::PlayerCounters { .. }
        | Event::Tap { .. }
        | Event::Untap { .. }
        | Event::Mana { .. }
        | Event::ResolutionPayment { .. }
        | Event::AbilityFinished
        | Event::GameRestarted
        | Event::StackArrival { .. }
        | Event::StackDeparture { .. }
        | Event::TokensCreated { .. }
        | Event::Cast { .. }
        | Event::Ability { .. }
        | Event::Attack { .. }
        | Event::Block { .. }
        | Event::StepBegins { .. }
        | Event::TurnPlanChanged(_)
        | Event::GainControl { .. }
        | Event::CoinFlip { .. }
        | Event::Lose { .. }
        | Event::Targeted { .. }
        | Event::Win { .. }
        | Event::Mutated { .. }
        | Event::TurnedFaceUp { .. }
        | Event::ClassLevel { .. }
        | Event::DesignationTaken { .. }
        | Event::CombatDamageBatch { .. } => 1,
    }
}
