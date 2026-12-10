//! Replicate and multikicker additional costs (CR 702.56a, CR 702.33c): how many times the
//! cost is paid, announced as an additional cost as the spell is cast (see CR 601.2b), and
//! added to the spell's total cost (see CR 601.2f).
//!
//! Implements: CR 702.56a, CR 702.33c, CR 702.33d
//!
//! [CR 702.56a](https://yawgatog.com/resources/magic-rules/#R70256a): "'Replicate [cost]'
//! means 'As an additional cost to cast this spell, you may pay [cost] any number of times'
//! and 'When you cast this spell, if a replicate cost was paid for it, copy it for each time
//! its replicate cost was paid. If the spell has any targets, you may choose new targets for
//! any of the copies.'"
//!
//! [CR 702.33c](https://yawgatog.com/resources/magic-rules/#R70233c): "'Multikicker [cost]'
//! means 'You may pay an additional [cost] any number of times as you cast this spell.' A
//! multikicker cost is a kicker cost." [CR 702.33d](https://yawgatog.com/resources/magic-rules/#R70233d):
//! "If a spell's controller declares the intention to pay any of that spell's kicker costs,
//! that spell has been 'kicked.' If a spell has two kicker costs or has multikicker, it may be
//! kicked multiple times."
//!
//! Multikicker asks the same question with [`Purpose::Multikicker`]. As the spell becomes
//! cast, a count of one or more marks the multikicker option paid, so the spell is kicked,
//! and the spell remembers the count ([`Memo::Kicked`]) for "for each time it was kicked".
//!
//! Priority offers a single cast option for a spell with replicate. Once X and any Phyrexian
//! payment are settled, casting computes the greatest number of times the replicate cost can
//! be paid on top of the spell's cost and asks [`Purpose::Replicate`] over `0..=max` when
//! `max > 0`. A game whose cards have no replicate option never reaches any of this
//! ([`Capability::Replicate`]).

use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::memos::Memo;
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
/// how many times to pay replicate or multikicker, where the spell has such an option in a
/// game whose cards have one, and otherwise the modes or the targets.
#[inline]
pub(super) fn after_phyrexian<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
) -> CastStep<L> {
    if t.can(Capability::Replicate) && option_of(t, entry).is_some() {
        CastStep::Replicate {
            most: L::Count::ZERO,
        }
    } else {
        super::modal::first(s, t, entry)
    }
}

/// The replicate or multikicker option printed on `entry`'s cast face, if `entry` is a spell
/// with one.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the replicate or multikicker option printed on the face being cast"
)]
#[cold]
#[inline(never)]
fn option_of<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> Option<CastingOption> {
    let StackItem::Spell { card, face, .. } = entry.item else {
        return None;
    };
    repeated(t.def(card).face(face)).map(|(_, option)| option)
}

/// The option printed on `face` whose cost may be paid any number of times, replicate or
/// multikicker, with its index among the face's options.
fn repeated(face: &Face) -> Option<(usize, CastingOption)> {
    face.casting
        .iter()
        .copied()
        .enumerate()
        .find(|(_, option)| {
            matches!(
                option,
                CastingOption::Replicate(_) | CastingOption::Multikicker(_)
            )
        })
}

/// Records the replicate or multikicker option after its mana was paid so the stack keeps
/// that choice after casting (CR 702.56a), and, for multikicker, the number of times it was
/// paid (CR 702.33c), which the spell and the permanent it becomes remember. Adding the
/// option sooner would also charge it as an ordinary additional cost.
#[allow(
    clippy::disallowed_methods,
    reason = "looks up the paid option on the face of a completed cast"
)]
#[cold]
#[inline(never)]
pub(super) fn record_paid<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    times: L::Count,
) -> Result<(), Full> {
    let entry = top(s);
    let (index, option) =
        repeated(t.def(entry.card()).face(entry.face())).expect("a spell paid replicate");
    let spell = entry.spell().expect("a spell").slot;
    s.record_paid_option(u8::try_from(index).expect("casting option indices fit in a byte"));
    if let CastingOption::Multikicker(_) = option {
        s.remember(spell, Memo::Kicked(times))?;
    }
    Ok(())
}

/// The number of times the spell in `slot` was kicked with its multikicker cost, read before
/// it moves so that the permanent it becomes remembers it too ([`remember_kicked`]).
#[inline]
pub(crate) fn times_kicked<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> L::Count {
    if t.can(Capability::Replicate) {
        s.times_kicked(slot)
    } else {
        L::Count::ZERO
    }
}

/// Has the permanent in `slot`, which a spell kicked `times` times just became, remember the
/// count ([`Memo::Kicked`]) for "for each time it was kicked" (see CR 702.33c).
#[inline]
pub(crate) fn remember_kicked<L: Layout>(
    s: &mut State<L>,
    slot: L::Slot,
    times: L::Count,
) -> Result<(), Full> {
    if times.is_zero() {
        return Ok(());
    }
    match s.permanent_at(slot) {
        Some(permanent) => s.remember(permanent.slot(), Memo::Kicked(times)),
        None => Ok(()),
    }
}

/// Adds `replicates` copies of `face`'s replicate or multikicker cost to `cost` (see CR 601.2f,
/// CR 702.56a and CR 702.33c).
#[cold]
#[inline(never)]
pub(super) fn add_cost<S: SymbolCount>(
    face: &Face,
    cost: ManaCost<u64>,
    replicates: u64,
) -> Result<ManaCost<u64, S>, Full> {
    let mut cost = S::from_printed(cost);
    let rep = repeated(face)
        .expect("a spell with a replicate cost")
        .1
        .cost();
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

/// The question of [`CastStep::Replicate`]: how many times to pay the replicate or
/// multikicker cost, from 0 up to the greatest affordable count.
#[cold]
#[inline(never)]
pub(super) fn decision<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
    player: crate::ids::Seat,
    max: L::Count,
) -> Result<Decision<L>, Full> {
    let option = option_of(t, entry).expect("a spell with a replicate cost");
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let max = u16::try_from(max.to_u64()).map_err(|_| Full::here())?;
    for n in 0..=max {
        out.push(Opt::Number(
            L::Count::try_from_u64(u64::from(n)).ok_or_else(Full::here)?,
        ))?;
    }
    let purpose = if let CastingOption::Multikicker(_) = option {
        Purpose::Multikicker
    } else {
        Purpose::Replicate
    };
    let prompt = Prompt::new(purpose).cost(option.cost()).most(max);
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
