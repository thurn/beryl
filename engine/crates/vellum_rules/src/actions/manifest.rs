//! Manifest (see [CR 701.40](https://yawgatog.com/resources/magic-rules/#R70140)). Turning a
//! manifested permanent face up is a special action, in [`crate::objects::face_down`].
//!
//! Implements: CR 701.40a, CR 701.40f, CR 708.3, CR 708.5

use crate::bitboard::Bitboard;
use crate::card::FaceIx;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, Reason};
use crate::state::{RuleKind, Zone};

/// The cards that can enter face down under any source-zone restriction ([CR 701.40f]):
/// "If an effect instructs a player to manifest a card and a rule or effect prohibits the
/// face-down object from entering the battlefield, that card isn’t manifested."
///
/// [CR 701.40f]: https://yawgatog.com/resources/magic-rules/#R70140f
pub(super) fn allowed<L: Layout>(
    game: &mut Game<'_, L>,
    cards: Bitboard<L::Slot>,
    player: Seat,
) -> Result<Bitboard<L::Slot>, Full> {
    if game.table.rules_of(RuleKind::CantEnterFromZone).is_empty() {
        return Ok(cards);
    }

    let mut allowed = Bitboard::EMPTY;
    for &card in game.state.in_game_order(game.table, cards)?.iter() {
        let from = game.state.object(card).zone();
        if !crate::continuous::rule_change::prohibits_entry_move(
            game.state,
            game.table,
            card,
            from,
            Some(player),
            FaceIx::DOWN,
        ) {
            allowed.insert(card);
        }
    }
    Ok(allowed)
}

/// Manifests the card in `card` for `player`, from whatever zone it is in
/// ([CR 701.40a](https://yawgatog.com/resources/magic-rules/#R70140a)): "To manifest a card,
/// turn it face down. It becomes a 2/2 face-down creature card with no text, no name, no
/// subtypes, and no mana cost. Put that card onto the battlefield face down."
///
/// It is turned face down before it enters
/// ([CR 708.3](https://yawgatog.com/resources/magic-rules/#R7083)): "Objects that are put onto
/// the battlefield face down are turned face down before they enter the battlefield, so the
/// permanent's enters-the-battlefield abilities won't trigger (if triggered) or have any effect
/// (if static)." So it enters with [`FaceIx::DOWN`] up, and its own replacement and enters
/// abilities never apply.
///
/// The battlefield is a public zone, but a face-down card isn't seen
/// (see [CR 400.2](https://yawgatog.com/resources/magic-rules/#R4002)): "Public zones are zones in
/// which all players can see the cards' faces, except for those cards that some rule or effect
/// specifically allow to be face down." Its controller may look at it (CR 708.5); another
/// player knows it only if they already did. A card a replacement effect put somewhere else
/// instead is not face down, and stays known to whoever saw it go there.
pub fn manifest<L: Layout>(
    game: &mut Game<'_, L>,
    card: L::Slot,
    player: Seat,
) -> Result<(), Full> {
    let s = &mut *game.state;
    let knew = s.who_knows(card);
    let entry = Entry {
        controller: Some(player),
        face: FaceIx::DOWN,
        ..Entry::default()
    };
    let (cards, to) = (Bitboard::single(card), Zone::Battlefield);
    event::move_batch_by(
        s,
        game.table,
        game.sink,
        player,
        cards,
        to,
        Reason::Effect,
        entry,
    )?;
    // A replacement effect may have put it elsewhere, such as exile ("if a nontoken creature
    // would enter and it wasn't cast, exile it instead"): then it is no face-down permanent,
    // and every player saw it go to a public zone.
    let o = s.object(card);
    if o.zone() != Zone::Battlefield || o.face() != FaceIx::DOWN {
        return Ok(());
    }
    // Each forgets alone: the result is the same in any order.
    let others = s.players().filter(|p| !knew.contains(p) && p != player);
    for p in others.in_seat_order() {
        s.forget(p, card);
    }
    Ok(())
}
