//! Replicate additional cost (CR 702.56a): how many times the replicate cost is paid,
//! announced as an additional cost as the spell is cast (see CR 601.2b), and added to the
//! spell's total cost (see CR 601.2f).
//!
//! Implements: CR 702.56a
//!
//! [CR 702.56a](https://yawgatog.com/resources/magic-rules/#R70256a): "'Replicate [cost]'
//! means 'As an additional cost to cast this spell, you may pay [cost] any number of times'
//! and 'When you cast this spell, if a replicate cost was paid for it, copy it for each time
//! its replicate cost was paid. If the spell has any targets, you may choose new targets for
//! any of the copies.'"
//!
//! Priority offers a single cast option for a spell with replicate. Once X and any Phyrexian
//! payment are settled, casting computes the greatest number of times the replicate cost can
//! be paid on top of the spell's cost and asks [`Purpose::Replicate`] over `0..=max` when
//! `max > 0`. A game whose cards have no replicate option never reaches any of this
//! ([`Capability::Replicate`]).

use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::card::{CastingOption, Face, ManaCost, Prompt, Purpose};
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::layout::{Large, Layout, Queue};
use crate::state::{
    AbilityRef, CastStep, Casting, ObjectRef, StackEntry, StackItem, State, TriggeredAbility,
};
use crate::table::{Capability, GameTable};

use super::costs::{Payability, total_cost};
use super::steps::top;

/// The step after Phyrexian payment (or after X if there are no Phyrexian symbols): choosing
/// how many times to pay replicate, where the spell has a replicate option in a game whose
/// cards have replicate, and otherwise the modes or the targets.
#[inline]
pub(super) fn after_phyrexian<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
) -> CastStep<L> {
    if t.can(Capability::Replicate) && cost_of(t, entry).is_some() {
        CastStep::Replicate {
            most: L::Count::ZERO,
        }
    } else {
        super::modal::first(s, t, entry)
    }
}

/// The replicate cost printed on `entry`'s cast face, if `entry` is a spell with replicate.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the replicate option printed on the face being cast"
)]
#[cold]
#[inline(never)]
fn cost_of<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> Option<ManaCost> {
    let StackItem::Spell { card, face, .. } = entry.item else {
        return None;
    };
    replicate_cost(t.def(card).face(face))
}

/// The replicate cost printed on `face`, if any.
fn replicate_cost(face: &Face) -> Option<ManaCost> {
    face.casting.iter().find_map(|option| {
        if let CastingOption::Replicate(cost) = *option {
            Some(cost)
        } else {
            None
        }
    })
}

/// Records the replicate option after its mana was paid so the stack keeps that
/// choice after casting (CR 702.56a). Adding it sooner would also charge it as an
/// ordinary additional cost.
#[allow(
    clippy::disallowed_methods,
    reason = "looks up the paid option on the face of a completed cast"
)]
#[cold]
#[inline(never)]
pub(super) fn record_paid<L: Layout>(s: &mut State<L>, t: &GameTable) {
    let entry = top(s);
    let index = t
        .def(entry.card())
        .face(entry.face())
        .casting
        .iter()
        .position(|option| matches!(option, CastingOption::Replicate(_)))
        .expect("a spell paid replicate");
    s.record_paid_option(u8::try_from(index).expect("casting option indices fit in a byte"));
}

/// Adds `replicates` copies of `face`'s replicate cost to `cost` (see CR 601.2f and
/// CR 702.56a).
#[cold]
#[inline(never)]
pub(super) fn add_cost<S: SymbolCount>(
    face: &Face,
    cost: ManaCost<u64>,
    replicates: u64,
) -> Result<ManaCost<u64, S>, Full> {
    let mut cost = S::from_printed(cost);
    let rep = replicate_cost(face).expect("a spell with a replicate cost");
    let add = |base: u64, each: u8| {
        u64::from(each)
            .checked_mul(replicates)
            .and_then(|scaled| base.checked_add(scaled))
            .ok_or_else(Full::here)
    };
    cost.generic = add(cost.generic, rep.generic)?;
    for (sum, each) in cost.symbols.iter_mut().zip(rep.symbols) {
        *sum = S::try_from(add((*sum).into(), each)?).map_err(|_| Full::here())?;
    }
    for (pair, _) in rep.hybrid.pairs() {
        let index = vellum_card::Hybrid::pair(pair).expect("a hybrid pair");
        let sum = add(cost.hybrid.count(index), rep.hybrid.count(index))?;
        cost.hybrid = cost
            .hybrid
            .try_with_count(index, sum)
            .ok_or_else(Full::here)?;
    }
    Ok(cost)
}

/// Settles [`CastStep::Replicate`] without asking when the player cannot afford even one
/// replicate payment: `c` then goes on to the modes or the targets.
#[cold]
#[inline(never)]
pub(super) fn settle<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &mut Casting<L>,
) -> Result<(), Full> {
    let max = max_replicates(s, t, c)?;
    if max.is_zero() {
        c.step = super::modal::first(s, t, top(s));
    } else {
        c.step = CastStep::Replicate { most: max };
    }
    Ok(())
}

/// The greatest number of times the player can pay the replicate cost on top of the spell's
/// cost (see CR 702.56a).
fn max_replicates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Count, Full> {
    let entry = top(s);
    let payability = Payability::of(s, t, entry);
    let option_limit = <L::Queue<Opt<L>, OPTIONS> as Queue<_>>::CAPACITY
        .saturating_sub(1)
        .min(usize::from(u16::MAX));
    for count in 1..=option_limit as u64 + 1 {
        let chosen = Casting {
            step: CastStep::TargetCount,
            replicates: L::Count::try_from_u64(count).ok_or_else(Full::here)?,
            ..*c
        };
        let payable = match total_cost(s, t, entry, &chosen) {
            Ok(cost) => payability.covers(s, t, &chosen, entry, cost)?,
            Err(full) if size_of::<L::Count>() == 1 => {
                if trial_pays_in_large(s, t, &chosen)? {
                    return Err(full);
                }
                false
            }
            Err(full) => return Err(full),
        };
        if !payable {
            return L::Count::try_from_u64(count - 1).ok_or_else(Full::here);
        }
    }
    // The next payment is affordable, but the decision cannot hold all the answers.
    Err(Full::here())
}

/// Check a cost that exceeds Small's symbol widths before deciding whether to widen.
/// The caster has chosen X and Phyrexian life, and has yet to pay for anything.
#[cold]
#[inline(never)]
fn trial_pays_in_large<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<bool, Full> {
    let wide = s.try_relayout::<Large>(t).map_err(|_| Full::here())?;
    let chosen = Casting {
        replicates: c.replicates.to_u64(),
        phyrexian_life: c.phyrexian_life,
        ..Casting::new(c.player, c.kind, CastStep::TargetCount)
    };
    let entry = top(&wide);
    let cost = total_cost(&wide, t, entry, &chosen)?;
    Payability::of(&wide, t, entry).covers(&wide, t, &chosen, entry, cost)
}

/// The question of [`CastStep::Replicate`]: how many times to pay the replicate cost, from 0
/// up to the greatest affordable count.
#[cold]
#[inline(never)]
pub(super) fn decision<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    player: crate::ids::Seat,
    max: L::Count,
) -> Result<Decision<L>, Full> {
    let rep = cost_of(t, entry).expect("a spell with a replicate cost");
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let max = u16::try_from(max.to_u64()).map_err(|_| Full::here())?;
    for n in 0..=max {
        out.push(Opt::Number(
            L::Count::try_from_u64(u64::from(n)).ok_or_else(Full::here)?,
        ))?;
    }
    let prompt = Prompt::new(Purpose::Replicate).cost(rep).most(max);
    Ok(Decision::options(player, DecisionKind::Mode, out, prompt))
}

/// Whether `of` is replicate's own cast trigger ([`vellum_card::Ability::replicate`]).
#[allow(
    clippy::disallowed_methods,
    reason = "reads the ability definition of the cast trigger to identify replicate"
)]
#[cold]
#[inline(never)]
fn is_trigger<L: Layout>(t: &GameTable, of: &AbilityRef<L, TriggeredAbility>) -> bool {
    of.ability
        .of_face(t.def(of.card).face(of.face))
        .is_replicate()
}

/// The count carried by a cast trigger, in a game where either count can be read.
#[cold]
#[inline(never)]
pub(crate) fn cast_amount<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    of: &AbilityRef<L, TriggeredAbility>,
    spell: ObjectRef<L>,
    replicates: L::Count,
) -> Result<L::Count, Full> {
    if t.can(Capability::Replicate) && is_trigger(t, of) {
        Ok(if of.source == Some(spell) {
            replicates
        } else {
            L::Count::ZERO
        })
    } else {
        super::steps::cast_before(s)
    }
}
