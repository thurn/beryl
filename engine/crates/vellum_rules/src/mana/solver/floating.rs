//! Comparing payment plans that leave floating mana.
//!
//! Implements: none. Compares plans without changing the game.

use vellum_kernel::UnsignedNumber as _;

use crate::card::ManaCost;
use crate::layout::{Layout, Table};

use super::{KINDS, Plan, PlanRef, Sources, Supply};

/// Whether plan `p` taps sources only to leave mana floating that they would make as well
/// left untapped, as plan `q` leaves them: `q` taps some of what `p` taps, sacrifices no more,
/// and leaves less floating, by mana the sources `p` taps beyond it could make. A player who
/// floated {R} from a Mountain pays a Lightning Bolt with it, not with their other Mountain,
/// so `p` is dominated (§10) and never offered or taken: mana floats only until the step
/// ends, and an untapped source makes it whenever its controller next has priority.
///
/// - [CR 106.4](https://yawgatog.com/resources/magic-rules/#R1064): "Each player's mana pool
///   empties at the end of each step and phase".
/// - see [CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a): "A player may activate
///   an activated mana ability whenever they have priority".
pub(super) fn floats_for_nothing<L: Layout>(
    sources: &Sources<L>,
    p: &Plan<L>,
    q: &Plan<L>,
) -> bool {
    if p == q
        || p.colors != q.colors
        || p.sequence.is_some()
        || q.sequence.is_some()
        || q.taps.iter().zip(p.taps.iter()).any(|(a, b)| a > b)
        || q.left.iter().zip(&p.left).any(|(a, b)| a > b)
        || sources.sacrificed(PlanRef::plain(q)) > sources.sacrificed(PlanRef::plain(p))
        || (sources.has_memory()
            && (p.remembered != q.remembered
                || sources.rides(PlanRef::plain(p)) != sources.rides(PlanRef::plain(q))))
    {
        return false;
    }
    let mut extra = Supply::<L>::NONE;
    for (i, c) in sources.classes().iter().enumerate() {
        extra.add(
            c.kinds,
            (u16::from(c.amount) * u16::from(p.taps[i] - q.taps[i])).into(),
        );
    }
    let mut more = [0; KINDS];
    for (m, (&a, &b)) in more.iter_mut().zip(p.left.iter().zip(&q.left)) {
        // A plan only dominates if the extra sources can make its floating remainder.
        let Ok(delta) = u8::try_from((a - b).to_u64()) else {
            return false;
        };
        *m = delta;
    }
    extra.pays(ManaCost::new(0, more))
}
