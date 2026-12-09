//! Matches the events of blocking pairs ("becomes blocked", "blocks or becomes blocked") and
//! of counters removed ("when the last time counter is removed").
//!
//! Implements: CR 509.3b, CR 509.3c, CR 509.3d

use vellum_card::{CounterKind, Filter, Words};
use vellum_kernel::Number as _;
use vellum_kernel::filter::Evaluate as _;
use vellum_kernel::listener::BlockedTrigger;

use super::subject::MatchSubject;
use crate::layout::Layout;
use crate::state::{ObjectRef, TriggerInfo};

/// One blocking pair, as an event a trigger may match.
#[derive(Clone, Copy)]
pub(super) struct Pair<L: Layout> {
    pub(super) attacker: ObjectRef<L>,
    pub(super) blocker: ObjectRef<L>,
    pub(super) first_for_attacker: bool,
    pub(super) first_for_blocker: bool,
}

/// What a blocking trigger of the subject's source triggers with on one pair, if it does: the
/// opposing creature, or for "becomes blocked" with no filter the attacker, as its object and
/// that object's controller as its player.
///
/// [CR 509.3c]: "An ability that reads '[This creature] becomes blocked' triggers only once when
/// that creature becomes blocked", so it reads only the attacker's first pair. [CR 509.3d]: "An
/// ability that reads '[This creature] becomes blocked by a creature' triggers once for each
/// creature that blocks it", so a filter reads every pair. The "blocks" half follows
/// [CR 509.3b]: "An ability that reads 'Whenever [this creature] blocks a creature, . . .'
/// triggers once for each attacking creature the creature with the ability blocks."
///
/// [CR 509.3b]: https://yawgatog.com/resources/magic-rules/#R5093b
/// [CR 509.3c]: https://yawgatog.com/resources/magic-rules/#R5093c
/// [CR 509.3d]: https://yawgatog.com/resources/magic-rules/#R5093d
#[cold]
#[inline(never)]
pub(super) fn blocked<L: Layout>(
    subject: &MatchSubject<'_, L>,
    kind: BlockedTrigger,
    pair: Pair<L>,
    words: impl Fn() -> Words,
) -> Option<TriggerInfo<L>> {
    let s = subject.state;
    let (by, other, first) = match kind {
        BlockedTrigger::BecomesBlocked { by } => {
            if !subject.matches(pair.attacker, &words) {
                return None;
            }
            if by.is_none() {
                return pair.first_for_attacker.then(|| {
                    let controller = s.controller(pair.attacker.slot);
                    TriggerInfo::new(Some(pair.attacker), controller, L::Count::ZERO)
                });
            }
            (by, pair.blocker, false)
        }
        BlockedTrigger::BlocksOrBecomesBlocked { by } => {
            if subject.matches(pair.blocker, &words) {
                (by, pair.attacker, pair.first_for_blocker)
            } else if subject.matches(pair.attacker, &words) {
                (by, pair.blocker, pair.first_for_attacker)
            } else {
                return None;
            }
        }
    };
    let passes = match by {
        None => first,
        Some(filter) => opposing_passes(subject, filter, other, &words),
    };
    passes.then(|| TriggerInfo::new(Some(other), s.controller(other.slot), L::Count::ZERO))
}

/// Whether the opposing creature of a pair passes the trigger's filter, read for the ability's
/// controller.
fn opposing_passes<L: Layout>(
    subject: &MatchSubject<'_, L>,
    filter: &Filter,
    other: ObjectRef<L>,
    words: impl Fn() -> Words,
) -> bool {
    subject.state.is_current(other)
        && filter.matches(
            subject.state,
            subject.table,
            other.slot,
            subject.controller,
            &words(),
        )
}

/// What "when the last [kind] counter is removed from [subject]" triggers with on a removal of
/// `removed` counters from `object`, if it does: none of that kind is left on it now, after the
/// removal. The object and the ability's controller.
#[cold]
#[inline(never)]
pub(super) fn last_counter<L: Layout>(
    subject: &MatchSubject<'_, L>,
    wanted: CounterKind,
    object: ObjectRef<L>,
    removed: CounterKind,
    words: impl Fn() -> Words,
) -> Option<TriggerInfo<L>> {
    (wanted == removed
        && subject.state.counters_of(object.slot, removed).is_zero()
        && subject.matches(object, words))
    .then(|| TriggerInfo::new(Some(object), subject.controller, L::Count::ZERO))
}
