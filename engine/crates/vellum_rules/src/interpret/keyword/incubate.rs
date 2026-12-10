//! Incubate ([CR 701.53]).
//!
//! [CR 701.53]: https://yawgatog.com/resources/magic-rules/#R70153

use vellum_card::{Amount, CardDef, Players};
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Entry;
use crate::state::CounterKind;
use crate::zones::tokens;

/// [`KeywordEffect::Incubate`](vellum_card::KeywordEffect::Incubate) ([CR 701.53a]): "To
/// incubate N, create an Incubator token that enters the battlefield with N +1/+1 counters on
/// it." The counters are on it as it enters (see CR 122.6), and incubating 0 still creates the
/// token, with none. Each player does it in turn order. The outcome is the tokens created.
///
/// [CR 701.53a]: https://yawgatog.com/resources/magic-rules/#R70153a
pub(super) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
    token: &'static CardDef,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let entry = Entry {
        counters: (!count.is_zero()).then_some((CounterKind::PlusOne, count)),
        ..Entry::default()
    };
    let mut created = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let game = run.game();
        let what = tokens::predefined(game.table, token);
        created |= tokens::create_entering(game, player, what, L::Count::ONE, entry)?;
    }
    Ok(Outcome::acted_on(run.state(), created))
}
