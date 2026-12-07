//! How many times a trigger triggers on one event: once, or once for each occurrence the
//! event holds.
//!
//! Implements: none. The trigger module declares the rule of occurrences (CR 603.2).

use super::draw;
use crate::card::{Subject, Trigger};
use crate::layout::Layout;
use crate::replacement::event::Event;
use crate::state::{ObjectRef, State};
use beryl_kernel::stacks::{TokenMultiplicity as _, TriggerBatch as _};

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

/// Computes the trigger batch `(count, per_member)` for a trigger firing in a batch-capable
/// layout (`State<Large>`), scaling by source multiplicity `Ms` and event multiplicity `Me`
/// (see CR 603.2c). Returns `None` when the resulting count is zero.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "only events carrying a stacked object slot scale by event multiplicity"
)]
pub(super) fn batch<L: Layout>(
    s: &State<L>,
    trigger: &Trigger,
    source: Option<ObjectRef<L>>,
    e: &Event<L>,
) -> Option<L::Batch> {
    let base = u64::from(times(s, trigger, e));
    if base == 0 {
        return None;
    }
    let ms = source
        .filter(|&r| s.is_current(r))
        .map_or(1, |r| s.multiplicity(r.slot));
    let total = match *e {
        Event::ZoneChange {
            object,
            multiplicity,
            ..
        } => pair_count(source, object, &trigger.subject, ms, multiplicity.get())
            .saturating_mul(base),
        Event::Damage {
            source: dmg_source, ..
        } => {
            let me = if s.is_current(dmg_source) {
                s.multiplicity(dmg_source.slot)
            } else {
                1
            };
            pair_count(source, dmg_source, &trigger.subject, ms, me).saturating_mul(base)
        }
        Event::Block { blocker, .. } => {
            let me = if s.is_current(blocker) {
                s.multiplicity(blocker.slot)
            } else {
                1
            };
            pair_count(source, blocker, &trigger.subject, ms, me).saturating_mul(base)
        }
        _ => ms.saturating_mul(base),
    };
    L::Batch::of(total, ms > 1)
}

/// Computes the trigger batch `(count, per_member)` for a leaves-the-battlefield look-back
/// trigger in a batch-capable layout (see CR 603.10a).
pub(super) fn look_back_batch<L: Layout>(
    s: &State<L>,
    subject: &Subject,
    source: Option<ObjectRef<L>>,
    left: ObjectRef<L>,
) -> Option<L::Batch> {
    let ms = source
        .filter(|&r| s.is_current(r))
        .map_or(1, |r| s.multiplicity(r.slot));
    let me = if s.is_current(left) {
        s.multiplicity(left.slot)
    } else {
        1
    };
    let total = pair_count(source, left, subject, ms, me);
    L::Batch::of(total, ms > 1)
}

/// Total trigger instances when `ms` identical source permanents observe `me` identical event
/// objects: self-triggers (`Subject::This`) fire once per member (`ms`), self-observing
/// "another" triggers fire `ms * (ms - 1)`, and distinct-slot pairs fire `ms * me`.
#[inline]
fn pair_count<L: Layout>(
    source: Option<ObjectRef<L>>,
    event_object: ObjectRef<L>,
    subject: &Subject,
    ms: u64,
    me: u64,
) -> u64 {
    if source.is_some_and(|src| src.slot == event_object.slot) {
        match subject {
            Subject::This => ms,
            Subject::Another(_) => ms.saturating_mul(ms.saturating_sub(1)),
            Subject::A(_) | Subject::AttachedTo | Subject::AttackingYouOrYourPlaneswalkers => {
                ms.saturating_mul(me)
            }
        }
    } else {
        ms.saturating_mul(me)
    }
}
