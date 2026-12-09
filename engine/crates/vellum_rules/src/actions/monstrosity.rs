//! Monstrosity ([CR 701.37](https://yawgatog.com/resources/magic-rules/#R70137)).
//!
//! The monstrous designation is a memo of the permanent (`State::is_monstrous`), which ends
//! as it leaves the battlefield and which no copy effect copies, since a copy reads only
//! copiable values.
//!
//! Implements: CR 701.37

use vellum_card::Amount;

use crate::bitboard::Bitboard;
use crate::card::Objects;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Number};
use crate::replacement::event::{Event, EventKind};
use crate::state::CounterKind;
use crate::zones::counters;
use crate::{continuous::layers, stack::trigger};

/// The permanent becomes monstrous with `count` +1/+1 counters ([CR 701.37a]): "'Monstrosity N'
/// means 'If this permanent isn't monstrous, put N +1/+1 counters on it and it becomes
/// monstrous.'" A permanent that is monstrous already, or that has left the battlefield, gets
/// nothing and does not become monstrous, so nothing triggers. The outcome is the permanent
/// if it became monstrous.
///
/// It stays monstrous ([CR 701.37b]): "Once a permanent becomes monstrous, it stays monstrous
/// until it leaves the battlefield. Monstrous is neither an ability nor part of the
/// permanent's copiable values."
///
/// [CR 701.37a]: https://yawgatog.com/resources/magic-rules/#R70137a
/// [CR 701.37b]: https://yawgatog.com/resources/magic-rules/#R70137b
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    amount: Amount,
) -> Result<Outcome<L>, Full> {
    let mut source = run.permanents(Objects::This);
    let Some(permanent) = run.state().next_permanent(&mut source) else {
        return Ok(Outcome::acted_on(run.state(), Bitboard::EMPTY));
    };
    if run.state().is_monstrous(permanent.slot()) {
        return Ok(Outcome::acted_on(run.state(), Bitboard::EMPTY));
    }
    let count = run.scene().amount(amount)?;
    let game = run.game();
    // The monstrosity action is an effect's instruction, so an effect puts the counters.
    if !count.is_zero() {
        counters::add(game, permanent, CounterKind::PlusOne, count, true)?;
    }
    // A replacement effect may have moved it as the counters were put on it.
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(Outcome::acted_on(game.state, Bitboard::EMPTY));
    };
    game.state.make_monstrous(permanent.slot())?;
    layers::refresh(game.state, game.table, game.sink)?;
    if game.table.listens_any().hears(EventKind::BecomesMonstrous) {
        let event = Event::BecomesMonstrous {
            object: permanent.into(),
            count,
        };
        trigger::match_event(game.state, game.table, &event)?;
    }
    let mut became = Bitboard::EMPTY;
    became.insert(permanent.slot());
    Ok(Outcome::acted_on(game.state, became))
}
