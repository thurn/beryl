//! Counters put on a permanent ([`TriggerEvent::CountersPut`]): matching one placement, and
//! the "one or more" form whose subject is any of several permanents, which an instruction
//! that puts counters on several permanents at once triggers only once.
//!
//! Implements: none. The trigger module declares the rules of trigger events (CR 603.2).

use super::subject::MatchSubject;
use super::{fire_through, fires, visit_kind, zone_batch};
use crate::card::{Subject, Trigger, TriggerEvent, Words};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::{Event, EventKind, MatchedEvent};
use crate::state::{CounterKind, ObjectRef, State, TriggerInfo};
use crate::table::GameTable;

/// One placement of counters: the permanent, the kind and how many were put.
pub(crate) type Placement<L> = (ObjectRef<L>, CounterKind, <L as Layout>::Count);

/// Whether a trigger on `kind` counters, or on any with `wanted` `None`, fires on `count`
/// counters of `put` put on `object`. Only a permanent has counters put on it (see
/// [CR 122.6]): putting counters on an object means "putting counters on that object while
/// it's on the battlefield and also to an object that's given counters as it enters the
/// battlefield." The object is the permanent,
/// the player its controller and the amount the counters put.
///
/// [CR 122.6]: https://yawgatog.com/resources/magic-rules/#R1226
#[cold]
#[inline(never)]
pub(super) fn put<L: Layout>(
    subject: &MatchSubject<'_, L>,
    wanted: Option<CounterKind>,
    object: ObjectRef<L>,
    put: CounterKind,
    count: L::Count,
    words: impl FnOnce() -> Words,
) -> Option<TriggerInfo<L>> {
    let s = subject.state;
    (wanted.is_none_or(|wanted| wanted == put)
        && s.is_current(object)
        && s.object(object.slot).on_battlefield()
        && subject.matches(object, words))
    .then(|| TriggerInfo::new(Some(object), s.controller(object.slot), count))
}

/// Whether `trigger` is the "one or more" form about any of several permanents ("whenever one
/// or more +1/+1 counters are put on creatures you control"), which triggers once for all the
/// permanents one instruction puts counters on ([`match_batched_counters`]).
fn across(trigger: &Trigger) -> bool {
    trigger.batched
        && matches!(trigger.event, TriggerEvent::CountersPut(_))
        && matches!(trigger.subject, Subject::A(_) | Subject::Another(_))
}

/// Matches the counters-put event `e` of one placement among several an instruction makes at
/// once, against every listener but the "one or more" ones about several permanents, which
/// [`match_batched_counters`] matches once the instruction is done. Out of line: only a game
/// with an ability that listens for counters put comes here.
#[cold]
#[inline(never)]
pub(crate) fn match_apart<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    e: &Event<L>,
) -> Result<(), Full> {
    let Some(m) = e.matched_secondary() else {
        return Ok(());
    };
    debug_assert_eq!(m.kind(), EventKind::CountersPut);
    visit_kind(s, t, EventKind::CountersPut, |s, trigger, of, words| {
        if across(trigger) {
            return Ok(());
        }
        fire_through(s, t, trigger, of, &m, words)
    })
}

/// Matches each "one or more counters are put on [permanents]" listener against all the
/// placements one instruction made, which [`match_apart`] left out. It fires once if any
/// matches (see [CR 603.2c]): "An ability triggers only once each time its trigger event
/// occurs." The first placement that matches is the trigger's object.
///
/// [CR 603.2c]: https://yawgatog.com/resources/magic-rules/#R6032c
#[cold]
#[inline(never)]
pub(crate) fn match_batched_counters<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    placed: &[Option<Placement<L>>],
) -> Result<(), Full> {
    if placed.is_empty() {
        return Ok(());
    }
    visit_kind(s, t, EventKind::CountersPut, |s, trigger, mut of, words| {
        if !across(trigger) {
            return Ok(());
        }
        for &(object, kind, count) in placed.iter().flatten() {
            let e = MatchedEvent::CountersPut {
                object,
                kind,
                count,
            };
            if let Some(info) = fires(s, t, trigger, &mut of, &e, words)?
                && zone_batch::queue_batched_zone_trigger(s, t, of, info, words)?
            {
                break;
            }
        }
        Ok(())
    })
}
