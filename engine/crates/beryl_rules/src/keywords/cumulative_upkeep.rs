//! Cumulative upkeep ([CR 702.24]): a triggered ability that imposes an increasing cost on a
//! permanent.
//!
//! [CR 702.24]: https://yawgatog.com/resources/magic-rules/#R70224
//!
//! The ability is [`Ability::cumulative_upkeep`], a triggered ability of its controller's
//! upkeep that holds the cost for one age counter. Its effect, [`Effect::CumulativeUpkeep`],
//! puts the counter on, then asks one question with the cost for every age counter on the
//! permanent: mana with [`Purpose::UnlessPays`], life with [`Purpose::UnlessPaysLife`].
//!
//! Implements: CR 702.24
//!
//! [`Ability::cumulative_upkeep`]: beryl_card::Ability::cumulative_upkeep
//! [`Effect::CumulativeUpkeep`]: beryl_card::Effect::CumulativeUpkeep
//! [`Purpose::UnlessPays`]: beryl_card::Purpose::UnlessPays
//! [`Purpose::UnlessPaysLife`]: beryl_card::Purpose::UnlessPaysLife

use beryl_card::{Amount, CostPart, CounterKind, Effect, ManaCost, Objects};
use beryl_kernel::{Number as _, UnsignedNumber as _};

use crate::card::Flow;
use crate::casting::payment;
use crate::continuous::combat_rules;
use crate::fixed::Full;
use crate::interpret::{Run, no_primitive};
use crate::layout::Layout;

/// "Put an age counter on this permanent."
static AGE: Effect = Effect::AddCounters {
    objects: Objects::This,
    kind: CounterKind::Age,
    count: Amount::Fixed(1),
};

/// "If you don't, sacrifice it."
static SACRIFICE: Effect = Effect::Sacrifice(Objects::This);

/// [`Effect::CumulativeUpkeep`] ([CR 702.24a]): "“Cumulative upkeep [cost]” means “At the
/// beginning of your upkeep, if this permanent is on the battlefield, put an age counter on
/// this permanent. Then you may pay [cost] for each age counter on it. If you don't, sacrifice
/// it.”" The counters are counted as it resolves, whichever ability put them there
/// ([CR 702.24b]): "each cumulative upkeep ability will count the total number of age counters
/// on the permanent at the time that ability resolves." The whole cost is paid at once or not
/// at all (CR 702.24a): "Partial payments aren't allowed." So it is one question with the
/// total, which a player who can't pay all of it is not asked. A permanent that has left the
/// battlefield gets no counter and is not paid for.
///
/// [CR 702.24a]: https://yawgatog.com/resources/magic-rules/#R70224a
/// [CR 702.24b]: https://yawgatog.com/resources/magic-rules/#R70224b
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(run: &mut Run<'_, '_, L>) -> Flow {
    if run.permanents(Objects::This).slots().is_empty() {
        return run.carry_out_or_nothing(None);
    }
    run.carry_out(&AGE)?;
    let ages = run
        .scene()
        .amount(Amount::Counters(Objects::This, CounterKind::Age))?;
    // The question is about the permanent the payment keeps.
    let about = run.scene().objects(Objects::This);
    let (game, resolution) = run.resolving();
    let (cost, player) = (resolution.ability.cost(), resolution.controller());
    let paid = match cost.parts() {
        [] => {
            let total = if cost.mana.is_zero() {
                ManaCost::NONE
            } else {
                let n = u32::try_from(ages.to_u64()).map_err(|_| Full::here())?;
                combat_rules::times(cost.mana, n)?
            };
            payment::may_pay(game, resolution, player, total, payment::UNLESS, about)?
        }
        [CostPart::Life(n)] if cost.mana.is_zero() => {
            let ages = L::Life::try_from_i64(ages.to_i64()).ok_or(Full::here())?;
            let total = L::Life::from(*n).checked_mul(ages).ok_or(Full::here())?;
            payment::may_pay_life(game, resolution, player, total, payment::UNLESS_LIFE, about)?
        }
        _ => no_primitive(&cost),
    };
    run.carry_out_or_nothing((!paid).then_some(&SACRIFICE))
}
