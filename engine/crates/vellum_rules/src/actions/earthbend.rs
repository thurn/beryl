//! Earthbend ([CR 701.66]).
//!
//! [CR 701.66]: https://yawgatog.com/resources/magic-rules/#R70166
//!
//! Implements: CR 701.66

use vellum_card::{Amount, CounterKind, EARTHBEND_BECOMES, Objects};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::continuous;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::stack::delayed_triggers;
use crate::state::TriggeredAbility;
use crate::zones::counters;

/// [`Effect::Earthbend`](vellum_card::Effect::Earthbend) ([CR 701.66a]): "“Earthbend N”
/// means “Target land you control becomes a 0/0 land creature with haste in addition to its
/// other types. Put N +1/+1 counters on it. When that land dies or is put into exile, return it
/// to the battlefield tapped under your control.”"
///
/// A land that has left the battlefield, or is no longer a legal target, gets none of it. The
/// land keeps its other types and the abilities they give it, and a land that is a creature
/// already has its base power and toughness set to 0/0 again. Each earthbend creates its own
/// delayed ability ([`TriggeredAbility::earthbend`]), which `delayed_triggers::fire_on_leaving`
/// fires or ends as the land leaves. The outcome is the land.
///
/// [CR 701.66a]: https://yawgatog.com/resources/magic-rules/#R70166a
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    target: Objects,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let lands = run.permanents(target);
    if lands.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    continuous::instruction(
        run,
        target,
        EARTHBEND_BECOMES,
        vellum_card::Duration::Indefinite,
    )?;
    counters::add_instruction(run, target, CounterKind::PlusOne, count)?;
    let (game, resolution) = run.resolving();
    let of = delayed_triggers::source_of(resolution, TriggeredAbility::earthbend());
    let mut left = lands;
    while let Some(land) = game.state.next_permanent(&mut left) {
        let one = Bitboard::single(land.slot());
        game.state
            .delay_trigger(of, L::Count::default(), one, None)?;
    }
    Ok(Outcome::acted_on(run.state(), lands.slots()))
}
