//! How many times a trigger triggers on one event: once, or once for each occurrence the
//! event holds.
//!
//! Implements: none. The trigger module declares the rule of occurrences (CR 603.2).

use super::draw;
use crate::card::{Subject, Trigger, TriggerEvent};
use crate::layout::Layout;
use crate::replacement::event::{MatchedEvent, Recipient};
use crate::state::{ObjectRef, State};
use vellum_card::DamageTaker;
use vellum_kernel::stacks::{TokenMultiplicity as _, TriggerBatch as _};

/// How many times a trigger that fires on `e` triggers: for a draw event, as many as the cards it
/// matches ([`draw::times`]) ([CR 603.2c]): "An ability triggers only once each time its trigger
/// event occurs. However, it can trigger repeatedly if one event contains multiple occurrences."
///
/// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
pub(super) fn times<L: Layout>(s: &State<L>, trigger: &Trigger, e: &MatchedEvent<L>) -> u8 {
    match *e {
        MatchedEvent::Draw { player, cards } => draw::times(
            s,
            trigger,
            player,
            vellum_kernel::UnsignedNumber::to_u8_saturating(cards),
        ),
        // "Whenever a +1/+1 counter is put on": once for each counter, unless it says "one or
        // more".
        MatchedEvent::CountersPut { count, .. } if !trigger.batched => {
            vellum_kernel::UnsignedNumber::to_u8_saturating(count)
        }
        MatchedEvent::Enters { .. }
        | MatchedEvent::Attack { .. }
        | MatchedEvent::Block { .. }
        | MatchedEvent::Damage { .. }
        | MatchedEvent::Step { .. }
        | MatchedEvent::Tokens { .. }
        | MatchedEvent::Cast { .. }
        | MatchedEvent::Discard { .. }
        | MatchedEvent::PutIntoGraveyard { .. }
        | MatchedEvent::LeavesGraveyard { .. }
        | MatchedEvent::Targeted { .. }
        | MatchedEvent::Mutated { .. }
        | MatchedEvent::TurnedFaceUp { .. }
        | MatchedEvent::Transformed { .. }
        | MatchedEvent::ClassLevel { .. }
        | MatchedEvent::BecomesMonstrous { .. }
        | MatchedEvent::DesignationTaken { .. }
        | MatchedEvent::CombatDamageBatch { .. }
        | MatchedEvent::Blocked { .. }
        | MatchedEvent::CountersRemoved { .. }
        | MatchedEvent::DealtDamage { .. }
        | MatchedEvent::Tapped { .. }
        | MatchedEvent::Untapped { .. }
        | MatchedEvent::LifeGained { .. }
        | MatchedEvent::LifeLost { .. }
        | MatchedEvent::CountersPut { .. }
        | MatchedEvent::Cycled { .. }
        | MatchedEvent::Crime { .. }
        | MatchedEvent::RingTempted { .. }
        | MatchedEvent::Copied { .. } => 1,
    }
}

/// Computes the trigger batch `(count, per_member)` for a trigger firing in a batch-capable
/// layout (`State<Large>`), scaling by source multiplicity `Ms` and event multiplicity `Me`
/// (see CR 603.2c). Returns `None` when the resulting count is zero.
pub(super) fn batch<L: Layout>(
    s: &State<L>,
    trigger: &Trigger,
    source: Option<ObjectRef<L>>,
    e: &MatchedEvent<L>,
) -> Option<L::Batch> {
    let base = u64::from(times(s, trigger, e));
    if base == 0 {
        return None;
    }
    let ms = source
        .filter(|&r| s.is_current(r))
        .map_or(1, |r| s.multiplicity(r.slot));
    let total = match *e {
        MatchedEvent::Enters {
            object,
            multiplicity,
            ..
        }
        | MatchedEvent::Discard {
            object,
            multiplicity,
        }
        | MatchedEvent::PutIntoGraveyard {
            object,
            multiplicity,
            ..
        }
        | MatchedEvent::LeavesGraveyard {
            object,
            multiplicity,
        } => pair_count(source, object, &trigger.subject, ms, multiplicity.get())
            .saturating_mul(base),
        MatchedEvent::Damage {
            source: dmg_source, ..
        } => {
            let me = if s.is_current(dmg_source) {
                s.multiplicity(dmg_source.slot)
            } else {
                1
            };
            pair_count(source, dmg_source, &trigger.subject, ms, me).saturating_mul(base)
        }
        // The object the trigger is about: the permanent dealt damage, or for a player dealt
        // damage, the source that dealt it. "Whenever you're dealt damage" counts the player
        // once for all the damage dealt at once, however many tokens a stack of sources holds.
        MatchedEvent::DealtDamage {
            source: dmg_source,
            to,
            ..
        } => {
            let object = match to {
                Recipient::Permanent(object) => object,
                Recipient::Player(_) => dmg_source,
            };
            let per_player = matches!(
                trigger.event,
                TriggerEvent::IsDealtDamage {
                    to: DamageTaker::Player,
                    ..
                }
            );
            let me = if s.is_current(object) && !per_player {
                s.multiplicity(object.slot)
            } else {
                1
            };
            pair_count(source, object, &trigger.subject, ms, me).saturating_mul(base)
        }
        MatchedEvent::Block { blocker } => {
            let me = if s.is_current(blocker) {
                s.multiplicity(blocker.slot)
            } else {
                1
            };
            pair_count(source, blocker, &trigger.subject, ms, me).saturating_mul(base)
        }
        MatchedEvent::Attack { .. }
        | MatchedEvent::Step { .. }
        | MatchedEvent::Tokens { .. }
        | MatchedEvent::Cast { .. }
        | MatchedEvent::Draw { .. }
        | MatchedEvent::Targeted { .. }
        | MatchedEvent::Mutated { .. }
        | MatchedEvent::TurnedFaceUp { .. }
        | MatchedEvent::Transformed { .. }
        | MatchedEvent::ClassLevel { .. }
        | MatchedEvent::BecomesMonstrous { .. }
        | MatchedEvent::DesignationTaken { .. }
        | MatchedEvent::CombatDamageBatch { .. }
        | MatchedEvent::Blocked { .. }
        | MatchedEvent::CountersRemoved { .. }
        | MatchedEvent::Tapped { .. }
        | MatchedEvent::Untapped { .. }
        | MatchedEvent::LifeGained { .. }
        | MatchedEvent::LifeLost { .. }
        | MatchedEvent::CountersPut { .. }
        | MatchedEvent::Cycled { .. }
        | MatchedEvent::Crime { .. }
        | MatchedEvent::RingTempted { .. }
        | MatchedEvent::Copied { .. } => ms.saturating_mul(base),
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
            Subject::Carried(_) => 0,
            Subject::Another(_) => ms.saturating_mul(ms.saturating_sub(1)),
            // Each member is "this" to itself and "another" to the rest.
            Subject::A(_)
            | Subject::ThisOr(_)
            | Subject::AttachedTo
            | Subject::AttackingYouOrYourPlaneswalkers => ms.saturating_mul(me),
        }
    } else {
        ms.saturating_mul(me)
    }
}
