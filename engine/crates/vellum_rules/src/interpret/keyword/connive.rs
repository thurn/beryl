//! Connive ([CR 701.50]).
//!
//! [CR 701.50]: https://yawgatog.com/resources/magic-rules/#R70150

use vellum_card::{Amount, Objects, Players, Types};
use vellum_kernel::reference::Permanent;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::actions::discard;
use crate::card::Stop;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::resolution::Resolution;
use crate::state::{CounterKind, Zone};
use crate::zones::{counters, drawing};

/// [`KeywordEffect::Connive`](vellum_card::KeywordEffect::Connive) ([CR 701.50a]): "Certain
/// spells and abilities instruct a permanent to connive. To do so, that permanent's controller
/// draws a card, then discards a card. If a nonland card is discarded this way, that player
/// puts a +1/+1 counter on the conniving permanent."
///
/// Connive N ([CR 701.50d]): "To have a permanent connive N, the permanent's controller draws N
/// cards, discards N cards, then puts a number of +1/+1 counters on the permanent equal to the
/// number of nonland cards discarded this way." A count of zero does nothing ([CR 701.50e]):
/// "If a permanent would connive 0, no connive event occurs."
///
/// A permanent that has left the battlefield still connives ([CR 701.50b]): "If a permanent is
/// no longer on the battlefield as an effect instructs it to connive, its last known
/// information is used to determine which object connived and who controlled it." This is so
/// of the ability's own source ([`Objects::This`]), and no counter is put on it. Nothing keeps
/// who last controlled a permanent that has left, so its controller is taken to be the
/// controller of what is resolving, as [explore](crate::actions::explore) does.
///
/// Several permanents connive one at a time ([CR 701.50c]): "If multiple permanents are
/// instructed to connive at the same time, the first player in APNAP order who controls (or,
/// in the case of a permanent no longer on the battlefield, last controlled; see rule
/// 701.50b) one or more of those permanents chooses one of them and it connives. Then this
/// process is repeated for each remaining instruction to connive." Each player's permanents
/// connive in the order they entered the battlefield rather than an order they choose. The
/// outcome is the permanents that connived.
///
/// [CR 701.50a]: https://yawgatog.com/resources/magic-rules/#R70150a
/// [CR 701.50b]: https://yawgatog.com/resources/magic-rules/#R70150b
/// [CR 701.50c]: https://yawgatog.com/resources/magic-rules/#R70150c
/// [CR 701.50d]: https://yawgatog.com/resources/magic-rules/#R70150d
/// [CR 701.50e]: https://yawgatog.com/resources/magic-rules/#R70150e
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    count: Amount,
) -> Result<Outcome<L>, Stop> {
    let n = run.scene().amount(count)?;
    if n.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let named = run.scene().objects(objects) & run.state().in_zone(Zone::Battlefield);
    let departed =
        objects == Objects::This && named.is_empty() && run.resolution().source().is_some();
    let you = run.you();
    for player in run.in_turn_order(Players::EachPlayer) {
        let state = run.state();
        let mut theirs = state.permanents_in(named.filter(|slot| state.controller(slot) == player));
        while let Some(permanent) = run.state().next_permanent(&mut theirs) {
            let (game, resolution) = run.resolving();
            connive(game, resolution, player, Some(permanent), n)?;
        }
        if departed && player == you {
            let (game, resolution) = run.resolving();
            connive(game, resolution, player, None, n)?;
        }
    }
    Ok(Outcome::acted_on(run.state(), named))
}

/// `player` draws `n` cards, discards `n` cards, and puts a +1/+1 counter on `permanent` for
/// each nonland card discarded, if it is still on the battlefield.
fn connive<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    permanent: Option<Permanent<L>>,
    n: L::Count,
) -> Result<(), Stop> {
    drawing::draw(game, player, n)?;
    let discarded = discard::discard_cards(game, resolution, player, n.to_u32_saturating())?;
    // A card in a graveyard has its front face's characteristics (see CR 712.6a).
    let nonland = discarded
        .filter(|slot| {
            !game
                .state
                .copiable(slot)
                .types(game.table)
                .contains(Types::LAND)
        })
        .count();
    if nonland == 0 {
        return Ok(());
    }
    if let Some(permanent) = permanent.and_then(|p| game.state().permanent(p.into())) {
        let counters_count = L::Count::saturating_from_usize(nonland as usize);
        // Conniving is an effect's instruction, so an effect puts the counters.
        counters::add(game, permanent, CounterKind::PlusOne, counters_count, true)?;
    }
    Ok(())
}
