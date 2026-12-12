//! Manifest (see [CR 701.40](https://yawgatog.com/resources/magic-rules/#R70140)) and cloak
//! (see [CR 701.58](https://yawgatog.com/resources/magic-rules/#R70158)). Turning a manifested
//! or cloaked permanent face up is a special action, in [`crate::objects::face_down`].
//!
//! Implements: CR 701.40a, CR 701.40e, CR 701.40f, CR 701.58a, CR 708.3, CR 708.5

use vellum_card::{FaceDownWay, Manifest, Objects};

use crate::bitboard::Bitboard;
use crate::card::{FaceIx, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, Reason};
use crate::state::{Memo, RuleKind, Zone};
use crate::zones::library;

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

/// Manifests or cloaks (`way`) the card in `card` for `player`, from whatever zone it is in
/// ([CR 701.40a](https://yawgatog.com/resources/magic-rules/#R70140a)): "To manifest a card,
/// turn it face down. It becomes a 2/2 face-down creature card with no text, no name, no
/// subtypes, and no mana cost. Put that card onto the battlefield face down." A cloaked card
/// also has ward {2} ([CR 701.58a](https://yawgatog.com/resources/magic-rules/#R70158a)): "It
/// becomes a 2/2 face-down creature card with ward {2}, no name, no subtypes, and no mana
/// cost." Its face is [`FaceDownWay::face`].
///
/// With `remember`, the permanent remembers it was manifested ([`Memo::Manifested`]), which
/// lets it be turned face up for its mana cost. Manifest dread passes `false`: its permanent
/// is told from a morph by having no [`Memo::Morphed`] (`State::manifested`), so the games
/// that already played it keep the states they had.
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
    way: FaceDownWay,
    remember: bool,
) -> Result<(), Full> {
    let s = &mut *game.state;
    let knew = s.who_knows(card);
    let entry = Entry {
        controller: Some(player),
        face: way.face(),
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
    if o.zone() != Zone::Battlefield || !o.face().is_face_down() {
        return Ok(());
    }
    // Each forgets alone: the result is the same in any order.
    let others = s.players().filter(|p| !knew.contains(p) && p != player);
    for p in others.in_seat_order() {
        s.forget(p, card);
    }
    if remember {
        s.remember(card, Memo::Manifested)?;
    }
    Ok(())
}

/// [`vellum_card::Effect::Manifest`]: "[player] manifests [cards]" or "cloaks [cards]". The top
/// of a library is manifested one card at a time
/// ([CR 701.40e](https://yawgatog.com/resources/magic-rules/#R70140e)): "If an effect instructs
/// a player to manifest multiple cards from their library, those cards are manifested one at a
/// time." So the library's top is read again after each. A card that a rule keeps off the
/// battlefield (CR 701.40f) stays where it is, and so does every card under it. The outcome is
/// the permanents put onto the battlefield.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    m: Manifest,
) -> Result<Outcome<L>, Stop> {
    let mut manifested = Bitboard::EMPTY;
    if let Objects::LibraryTop { players, count } = m.cards {
        let manifesters = run.scene().players(m.player);
        for owner in run.in_turn_order(*players) {
            let player = if manifesters.contains(owner) {
                owner
            } else {
                match manifesters.in_seat_order().next() {
                    Some(player) => player,
                    None => continue,
                }
            };
            for _ in 0..count {
                let (game, _) = run.resolving();
                let top = library::top(game.state, owner, 1);
                let Some(card) = top.sole() else {
                    break;
                };
                if allowed(game, top, player)?.is_empty() {
                    break;
                }
                manifest(game, card, player, m.way, true)?;
                manifested.insert(card);
            }
        }
    } else {
        let cards = run.scene().objects(m.cards);
        let Some(player) = run.one(m.player) else {
            return Ok(Outcome::default());
        };
        let (game, _) = run.resolving();
        let cards = allowed(game, cards, player)?;
        for &card in game.state.in_game_order(game.table, cards)?.iter() {
            manifest(game, card, player, m.way, true)?;
            manifested.insert(card);
        }
    }
    Ok(run.now_in(manifested, Zone::Battlefield))
}
