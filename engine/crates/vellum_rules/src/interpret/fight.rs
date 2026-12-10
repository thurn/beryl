//! Fight ([`vellum_card::Effect::Fight`]): two creatures deal damage equal to their power to each
//! other.
//!
//! Implements: CR 701.14

use vellum_card::{Objects, Types};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::bitboard::Bitboard;
use crate::combat::damage;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Recipient;

/// "[First] fights [second]" ([CR 701.14a]): "A spell or ability may instruct a creature to fight
/// another creature or it may instruct two creatures to fight each other. Each of those creatures
/// deals damage equal to its power to the other creature."
///
/// Each operand names one creature on the battlefield, or neither fights ([CR 701.14b]): "If one
/// or both creatures instructed to fight are no longer on the battlefield or are no longer
/// creatures, neither of them fights or deals damage. If one or both creatures are illegal
/// targets for a resolving spell or ability that instructs them to fight, neither of them fights
/// or deals damage." An illegal target names nothing (see CR 608.2b).
///
/// Both powers are read before either creature is dealt damage, so damage that changes power
/// cannot change the other half, and the two are dealt as one event (the instruction's events
/// are kept together, [`super::run`]'s `at_once`). A creature that fights itself is dealt twice
/// its power at once ([CR 701.14c]): "If a creature fights itself, it deals damage to itself
/// equal to twice its power." The damage isn't combat damage ([CR 701.14d]): "The damage dealt
/// when a creature fights isn't combat damage."
///
/// [CR 701.14a]: https://yawgatog.com/resources/magic-rules/#R70114a
/// [CR 701.14b]: https://yawgatog.com/resources/magic-rules/#R70114b
/// [CR 701.14c]: https://yawgatog.com/resources/magic-rules/#R70114c
/// [CR 701.14d]: https://yawgatog.com/resources/magic-rules/#R70114d
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    first: Objects,
    second: Objects,
) -> Result<Outcome<L>, Full> {
    let (Some(a), Some(b)) = (fighter(run, first), fighter(run, second)) else {
        return Ok(Outcome::NOTHING);
    };
    let power = |slot| run.state().derived(slot).power.to_i64().max(0);
    let mut fought = Bitboard::single(a);
    fought.insert(b);
    let s = run.state();
    let (Some(first), Some(second)) = (s.permanent_at(a), s.permanent_at(b)) else {
        unreachable!("a fighter is on the battlefield");
    };
    let (first, second) = (first.into(), second.into());
    let dealt = if a == b {
        let amount = count::<L>(power(a).saturating_mul(2))?;
        damage::deal(
            run.game(),
            first,
            Recipient::Permanent(first),
            amount,
            false,
        )?
        .to_u64()
    } else {
        let (to_second, to_first) = (count::<L>(power(a))?, count::<L>(power(b))?);
        let one = damage::deal(
            run.game(),
            first,
            Recipient::Permanent(second),
            to_second,
            false,
        )?;
        let other = damage::deal(
            run.game(),
            second,
            Recipient::Permanent(first),
            to_first,
            false,
        )?;
        one.to_u64().saturating_add(other.to_u64())
    };
    Outcome::of(fought, u32::try_from(dealt).map_err(|_| Full::here())?)
}

impl<L: Layout> Run<'_, '_, L> {
    /// The creatures that would fight, for the question of a "you may have [first] fight
    /// [second]": none when either side names no creature on the battlefield, since then
    /// neither fights (see CR 701.14b).
    pub(crate) fn fighters(&self, first: Objects, second: Objects) -> Bitboard<L::Slot> {
        match (fighter(self, first), fighter(self, second)) {
            (Some(a), Some(b)) => {
                let mut fighters = Bitboard::single(a);
                fighters.insert(b);
                fighters
            }
            _ => Bitboard::EMPTY,
        }
    }
}

/// The one creature on the battlefield that `objects` names, if it names exactly one.
fn fighter<L: Layout>(run: &Run<'_, '_, L>, objects: Objects) -> Option<L::Slot> {
    let slot = run.permanents(objects).slots().sole()?;
    run.state()
        .derived(slot)
        .types
        .contains(Types::CREATURE)
        .then_some(slot)
}

/// `amount` of damage as the layout's count.
fn count<L: Layout>(amount: i64) -> Result<L::Count, Full> {
    L::Count::try_from_i64(amount).ok_or(Full::here())
}
