//! Linked abilities (see [CR 607](https://yawgatog.com/resources/magic-rules/#R607)): the cards
//! one ability of an object exiles, which another of its abilities refers to.
//!
//! Implements: CR 106.5, CR 607.2a, CR 607.3

use vellum_card::{Objects, Types};

use crate::actions::exile;
use crate::bitboard::Bitboard;
use crate::filter::{Evaluate, Filter};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::state::{Memo, ObjectRef, State, Zone};
use crate::table::GameTable;
use vellum_kernel::memos::LinkKind;

/// The mana kinds named by the colors of cards exiled with `source` ([CR 607.3]):
/// "If that ability asks for any information about the exiled card, such as a characteristic
/// or mana value, it gets multiple answers." The union is empty if there are no colored cards
/// ([CR 106.5]): "If an ability would produce one or more mana of an undefined type, it
/// produces no mana instead."
///
/// [CR 607.3]: https://yawgatog.com/resources/magic-rules/#R6073
/// [CR 106.5]: https://yawgatog.com/resources/magic-rules/#R1065
#[cold]
#[inline(never)]
pub(crate) fn exiled_colors<L: Layout>(s: &State<L>, t: &GameTable, source: ObjectRef<L>) -> u8 {
    s.linked(LinkKind::ExiledWith, source)
        .fold(0, |colors, slot| colors | s.colors(t, slot).0)
}

/// Exiles a card, linked to `source`, the object whose ability exiles it, so that the
/// source's other abilities can find it among the cards "exiled with" it
/// ([CR 607.2a](https://yawgatog.com/resources/magic-rules/#R6072a)): "If an object has an
/// activated or triggered ability printed on it that instructs a player to exile one or
/// more cards and an ability printed on it that refers either to "the exiled cards" or to
/// cards "exiled with [this object]," these abilities are linked." A source that has left
/// its zone since is gone, and so is the link: nothing can refer to it any more.
pub fn exile_linked<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    object: ObjectRef<L>,
    source: ObjectRef<L>,
) -> Result<(), Full> {
    let Some(object) = game.state.current(object) else {
        return Ok(());
    };
    exile_and_link(
        game,
        player,
        Bitboard::single(object.reference().slot),
        source,
    )
}

/// Exiles `objects`, which `player` takes out of a shared library or graveyard, and links them
/// to `source`.
fn exile_and_link<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    objects: Bitboard<L::Slot>,
    source: ObjectRef<L>,
) -> Result<(), Full> {
    exile::exile(game, player, objects)?;
    let exiled = objects & game.state.in_zone(Zone::Exile);
    link(game, exiled, source, LinkKind::ExiledWith)
}

/// Has each of `moved`, in game order, remember `source` as `link` says, if `source` is still
/// the object whose ability moved them. A source that has left its zone since is a new object
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)), so nothing is linked
/// to it.
pub fn link<L: Layout>(
    game: &mut Game<'_, L>,
    moved: Bitboard<L::Slot>,
    source: ObjectRef<L>,
    link: LinkKind,
) -> Result<(), Full> {
    if game.state.current(source).is_none() {
        return Ok(());
    }
    let memo = Memo::linked(link, source);
    for &slot in game.state.in_game_order(game.table, moved)?.iter() {
        game.state.remember(slot, memo)?;
    }
    Ok(())
}

/// [`Effect::ExileLinked`](vellum_card::Effect::ExileLinked): "Exile [cards]", linked to the
/// object the ability is on (CR 607.2a). The outcome is the cards that are in exile.
///
/// An ability with no source, such as an emblem's, does nothing here
/// ([`Resolution::needed_source`](crate::resolution::Resolution::needed_source)).
pub(crate) fn exile_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    cards: Objects,
) -> Result<Outcome<L>, Full> {
    let Some(source) = run.resolution().needed_source() else {
        return Ok(Outcome::NOTHING);
    };
    let cards = run.elsewhere_than(cards, Zone::Exile);
    run.remember(cards)?;
    let taker = run.taker();
    exile_and_link(run.game(), taker, cards, source)?;
    Ok(run.now_in(cards, Zone::Exile))
}

/// The creatures on the battlefield that convoked `source` (see
/// [CR 702.51a](https://yawgatog.com/resources/magic-rules/#R70251a)).
pub(crate) fn convoked<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: ObjectRef<L>,
    you: Seat,
) -> Bitboard<L::Slot> {
    let convokers = s.linked(LinkKind::Convoked, source);
    if convokers.is_empty() {
        return Bitboard::EMPTY;
    }
    let on_board: Bitboard<_> = s.battlefield().iter().copied().collect();
    Filter::Types(Types::CREATURE).select(
        s,
        t,
        convokers & on_board,
        you,
        &vellum_card::Words::NONE,
    )
}
