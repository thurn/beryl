//! Monstrosity ([CR 701.37](https://yawgatog.com/resources/magic-rules/#R70137)).
//!
//! The monstrous designation is a memo of the permanent (`State::is_monstrous`), which ends
//! as it leaves the battlefield and which no copy effect copies, since a copy reads only
//! copiable values.
//!
//! Implements: CR 701.37

use beryl_card::Amount;

use crate::bitboard::Bitboard;
use crate::card::Objects;
use crate::fixed::Full;
use crate::game::Game;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Number};
use crate::replacement::event::Event;
use crate::state::CounterKind;
use crate::zones::counters;
use crate::{continuous::layers, stack::trigger};
use beryl_kernel::reference::Permanent;

/// The permanent becomes monstrous with `count` +1/+1 counters ([CR 701.37a]): "'Monstrosity N'
/// means 'If this permanent isn't monstrous, put N +1/+1 counters on it and it becomes
/// monstrous.'" A permanent that is monstrous already, or that has left the battlefield, gets
/// nothing and does not become monstrous, so nothing triggers. Whether it became monstrous.
///
/// It stays monstrous ([CR 701.37b]): "Once a permanent becomes monstrous, it stays monstrous
/// until it leaves the battlefield. Monstrous is neither an ability nor part of the
/// permanent's copiable values."
///
/// [CR 701.37a]: https://yawgatog.com/resources/magic-rules/#R70137a
/// [CR 701.37b]: https://yawgatog.com/resources/magic-rules/#R70137b
#[cold]
#[inline(never)]
pub fn monstrosity<L: Layout>(
    game: &mut Game<'_, L>,
    permanent: Permanent<L>,
    count: L::Count,
) -> Result<bool, Full> {
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(false);
    };
    if game.state.is_monstrous(permanent.slot()) {
        return Ok(false);
    }
    // The monstrosity action is an effect's instruction, so an effect puts the counters.
    if !count.is_zero() {
        counters::add(game, permanent, CounterKind::PlusOne, count, true)?;
    }
    // A replacement effect may have moved it as the counters were put on it.
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(false);
    };
    game.state.make_monstrous(permanent.slot())?;
    layers::refresh(game.state, game.table, game.sink)?;
    let became = Event::BecomesMonstrous {
        object: permanent.into(),
        count,
    };
    trigger::match_event(game.state, game.table, &became)?;
    Ok(true)
}

/// [`Effect::Monstrosity`](beryl_card::Effect::Monstrosity): "Monstrosity [count]" of the
/// source of what is resolving. The outcome is the permanent if it became monstrous.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let count = run.scene().count_amount(count)?;
    let count = L::Count::try_from_i64(i64::from(count)).ok_or(Full::here())?;
    let mut became = Bitboard::EMPTY;
    let mut left = run.permanents(Objects::This);
    if let Some(permanent) = run.state().next_permanent(&mut left) {
        let (game, _) = run.resolving();
        if monstrosity(game, permanent, count)? {
            became.insert(permanent.slot());
        }
    }
    Ok(Outcome::acted_on(run.state(), became))
}
