//! The new targets a spell or ability may be given in place of one it has: a copy's, as it is
//! made, and an entry's on the stack, as an effect changes them. Also the candidates of
//! "[spell or ability] with a single target".
//!
//! Implements: CR 115.9a

use crate::card::{TargetSpec, Words};
use crate::layout::{Layout, Queue as _};
use crate::state::{StackEntry, State, TargetPlace, placed};
use crate::table::GameTable;

use super::{Itself, TargetSet, candidates_through};
use crate::casting::steps::target_spec;

/// The new targets `entry` may have in place of its target at `place`, for the spec `spec`
/// that target was chosen for, where `itself` says what `entry` is: a copy of a spell made
/// before it is on the stack ([`Itself::copy`]), or an entry on the stack whose targets an
/// effect changes ([`Itself::changing`]).
///
/// A copy's controller chooses among them as the copy is made (see [CR 707.10c]): "If the
/// player chooses to change some or all of the targets, the new targets must be legal. Once
/// the player has decided what the copy's targets will be, the copy is put onto the stack
/// with those targets." The candidates of that target's spec now, less the targets `entry`
/// has for the same spec: the same target can't be chosen twice for one instance of the word
/// "target" (see [CR 115.3]). The target at `place` itself is among them only if it is still
/// legal; the caller offers to keep it, or takes it out. An entry on the stack reads its
/// candidates through its own source and wording, as it chose them.
///
/// [CR 707.10c]: https://yawgatog.com/resources/magic-rules/#R70710c
/// [CR 115.3]: https://yawgatog.com/resources/magic-rules/#R1153
pub(crate) fn new_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    spec: &TargetSpec,
    place: TargetPlace,
    itself: Itself<L>,
) -> TargetSet<L> {
    let spec_ix = entry.targets.as_slice()[place.index()].spec();
    let (source, words) = match itself.changing {
        Some(_) => (entry.source(), s.entry_words(entry)),
        // A copy has no source, and its words are the original's as printed.
        None => (None, Words::NONE),
    };
    let mut set = candidates_through(
        s,
        t,
        spec,
        entry.controller(),
        itself,
        vellum_kernel::UnsignedNumber::to_u8_saturating(entry.x),
        source,
        words,
    );
    if let Some(own) = itself.changing.filter(|&own| own < 64) {
        set.abilities &= !(1 << own);
    }
    for (other, target) in placed(entry.targets.as_slice()) {
        if other != place && target.spec() == spec_ix {
            set.remove(target);
        }
    }
    set
}

/// The legal targets other than its own that the target at `at` of the entry at `place` on
/// the stack may be changed to, as an effect changes it (see CR 115.7a): "each target can be
/// changed only to another legal target." None where the target's spec is unknown.
pub(crate) fn changed_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    place: usize,
    at: TargetPlace,
) -> Option<TargetSet<L>> {
    let entry = &s.stack()[place];
    let target = entry.targets.as_slice()[at.index()];
    let spec = target_spec(s, t, entry, target.spec())?;
    let mut set = new_targets(s, t, entry, spec, at, Itself::changing(entry, place));
    set.remove(target);
    Some(set)
}

/// The members of `set` that a spec "with a single target" may choose ([CR 115.9a]): "An
/// object that looks for a "[spell or ability] with [a number of] targets" checks the number
/// of times any object or player was chosen as the target of that spell or ability when it
/// was put on the stack, not the number of its targets that are currently legal. If the same
/// object or player became a target more than once, each of those instances is counted
/// separately." Each chosen target is one entry of a stack entry's targets, so a spell or
/// ability with exactly one entry passes. A permanent in `set` passes as it is.
///
/// [CR 115.9a]: https://yawgatog.com/resources/magic-rules/#R1159a
#[cold]
#[inline(never)]
pub(super) fn with_a_single_target<L: Layout>(s: &State<L>, mut set: TargetSet<L>) -> TargetSet<L> {
    for (place, entry) in s.stack().iter().enumerate() {
        if entry.targets.len() == 1 {
            continue;
        }
        if let Some(spell) = entry.spell() {
            set.objects.remove(spell.slot);
        } else if place < 64 {
            set.abilities &= !(1 << place);
        }
    }
    set
}
