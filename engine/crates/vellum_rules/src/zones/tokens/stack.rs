//! Stackable token creation predicate and copy-on-write split helpers for `Large` states.
//!
//! Implements: none. Layout optimization for identical battlefield tokens in `State<Large>`.

use vellum_card::{AbilityKind, Effect, Objects, Subtype};
use vellum_kernel::reference::Permanent;
use vellum_kernel::stacks::TokenMultiplicity as _;

use crate::fixed::Full;
use crate::layout::Layout;
use crate::query::Copiable;
use crate::state::State;
use crate::table::GameTable;

/// Whether a batch of identical tokens with copiable values `what` may be represented as one
/// stacked pool slot in layout `L`.
///
/// Always `false` in `Small`, and in a `Large` game whose table has token stacks switched off
/// ([`GameTable::without_batches`]). Otherwise, in `Large`, plain, keyword, activated, triggered, and self-only
/// static (`Objects::This`) tokens stack; tokens with non-self layer static abilities,
/// replacement effects, rule changes, or `Capability::ChoosesAsEnters` (such as Auras) allocate
/// individual slots.
#[allow(
    clippy::disallowed_methods,
    reason = "inspecting a token's definition before creation to check stackability"
)]
pub(crate) fn can_stack<L: Layout>(t: &GameTable, what: &Copiable<L>) -> bool {
    if !L::Multiplicity::SUPPORTED || !t.batches() {
        return false;
    }
    if !what.may_replace(t).is_empty() || !what.rules(t).is_empty() {
        return false;
    }
    // Auras set `Capability::ChoosesAsEnters` because each entering Aura chooses a host.
    if t.subtypes().has(Subtype::Aura).of(what.subtypes(t)) {
        return false;
    }
    let blocks_stack = |a: &vellum_card::Ability| {
        a.layer()
            .is_some_and(|spec| !matches!(spec.affected, Objects::This))
            || a.replacement().is_some()
            || a.rule().is_some()
            || a.kind() == AbilityKind::ManaChange
    };
    if what.face(t).abilities.iter().any(blocks_stack) {
        return false;
    }
    for (card, face) in what.merged_faces(t) {
        if t.def(card).face(face).abilities.iter().any(blocks_stack) {
            return false;
        }
    }
    if what
        .given_abilities(t)
        .any(|(card, face, grant)| blocks_stack(&t.def(card).face(face).grants[grant.index()]))
    {
        return false;
    }
    true
}

/// Peels 1 token off `slot` via [`State::split_token_stack`] when `slot` is a stacked token
/// with `multiplicity > 1`, returning the newly allocated single-token slot. Returns `slot`
/// unchanged when unstacked or in `Small`.
#[inline]
pub(crate) fn split_one<L: Layout>(s: &mut State<L>, slot: L::Slot) -> Result<L::Slot, Full> {
    if L::Multiplicity::SUPPORTED && s.multiplicity(slot) > 1 {
        return s.split_token_stack(slot, 1);
    }
    Ok(slot)
}

/// [`split_one`] for a validated battlefield [`Permanent`], returning the peeled single-token
/// permanent when `permanent` was a stack of `multiplicity > 1`.
#[inline]
pub(crate) fn split_permanent<L: Layout>(
    s: &mut State<L>,
    permanent: Permanent<L>,
) -> Result<Permanent<L>, Full> {
    if L::Multiplicity::SUPPORTED && s.multiplicity(permanent.slot()) > 1 {
        let new_slot = s.split_token_stack(permanent.slot(), 1)?;
        return Ok(s
            .permanent_at(new_slot)
            .expect("a newly split token is on the battlefield"));
    }
    Ok(permanent)
}

/// Whether the body of an [`Effect::ForEachObject`] can act differently on individual members
/// of a token stack (asks a player a choice, picks at random, or attaches), requiring each
/// stacked token to be peeled one at a time instead of running uniformly on the stack.
#[inline]
pub(crate) fn is_non_uniform_body(effect: &Effect) -> bool {
    effect.asks() || has_per_object_mutation(effect)
}

fn has_per_object_mutation(effect: &Effect) -> bool {
    if matches!(effect, Effect::Attach { .. } | Effect::ChooseAtRandom(_)) {
        return true;
    }
    if let Effect::Sequence(steps) = effect {
        return steps.iter().any(has_per_object_mutation);
    }
    if let Effect::If {
        then, otherwise, ..
    } = effect
    {
        return has_per_object_mutation(then) || otherwise.is_some_and(has_per_object_mutation);
    }
    if let Effect::May { effect, .. }
    | Effect::ForEachPlayer { effect, .. }
    | Effect::ForEachObject { effect, .. } = effect
    {
        return has_per_object_mutation(effect);
    }
    false
}
