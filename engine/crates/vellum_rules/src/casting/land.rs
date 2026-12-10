//! Playing a land: the special action and the questions a land asks as it enters.
//!
//! Implements: CR 116.2a, CR 116.3, CR 305.1

use crate::bitboard::Bitboard;
use crate::decision::{Decision, Opt};
use crate::engine::land_face;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::interpret::catalog;
use crate::layout::Layout;
use crate::replacement::{
    self,
    event::{self, Entry, Reason, Sink},
};
use crate::state::{Pending, RuleKind, State, Zone, ZoneKey};
use crate::table::{Capability, GameTable};
use vellum_card::Governed;

/// Plays a land: a special action that puts it onto the battlefield. A land that enters
/// tapped unless its controller pays life asks them first, and one that chooses a value as it
/// enters asks them for it.
///
/// [CR 305.1](https://yawgatog.com/resources/magic-rules/#R3051): "Playing a land is a
/// special action; it doesn't use the stack (see rule 116). Rather, the player simply puts the
/// land onto the battlefield."
///
/// [CR 116.3](https://yawgatog.com/resources/magic-rules/#R1163): "If a player takes a special
/// action, that player receives priority afterward."
///
/// See [CR 119.4](https://yawgatog.com/resources/magic-rules/#R1194): "If a cost or effect allows
/// a player to pay an amount of life greater than 0, the player may do so only if their life
/// total is greater than or equal to the amount of the payment."
///
/// The land is in its owner's hand, in exile under a permission to play it
/// ([`permitted_lands`]), or in a graveyard or on top of a library under a rule change
/// ([`rule_lands`]).
pub(crate) fn play_land<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
) -> Result<(), Full> {
    debug_assert!(matches!(
        s.object(slot).zone(),
        Zone::Hand | Zone::Exile | Zone::Graveyard | Zone::Library
    ));
    s.count_land_played(player);
    s.give_priority(player);
    let face = land_face(s, t, slot).expect("a land face");
    let entry = Entry {
        face,
        controller: Some(player),
        ..Entry::default()
    };
    match crate::replacement::life_to_enter(s, t, slot, entry)? {
        Some(life) if crate::game::life::can_pay(s, t, player, life) => {
            s.ask(Pending::EnterPayingLife { slot, life });
            Ok(())
        }
        _ => enter_or_choose(s, t, sink, slot, false),
    }
}

/// Puts the land being played onto the battlefield, or first asks for the cost it enters only
/// if its controller pays ([`Pending::EnterPaying`]) or the value it chooses as it enters
/// ([`Pending::EnterChoosing`]).
pub(crate) fn enter_or_choose<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    pay_life: bool,
) -> Result<(), Full> {
    if t.can(Capability::ChoosesAsEnters) && asks_cost(s, t, sink, slot, pay_life)? {
        return Ok(());
    }
    choose_or_enter(s, t, sink, slot, pay_life)
}

/// Asks the controller of the land being played for the cost it enters only if they pay
/// ([`Pending::EnterPaying`]): whether they pay an optional cost, or else which objects pay
/// it. Returns whether the land has such a cost. One they cannot pay asks nothing: the land
/// is put into its owner's graveyard ([`decline`]), and it was still played. Out of line:
/// only a game with a card that chooses as it enters comes here.
#[cold]
#[inline(never)]
fn asks_cost<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    pay_life: bool,
) -> Result<bool, Full> {
    let Some((cost, may)) = replacement::cost_to_enter(s, t, slot, played(s, t, slot), None)?
    else {
        return Ok(false);
    };
    if replacement::payable_with(s, t, s.turn().active(), slot, cost).is_none() {
        decline(s, t, sink, slot)?;
        return Ok(true);
    }
    s.ask(Pending::EnterPaying {
        slot,
        pay_life,
        picked: (!may).then_some(Bitboard::EMPTY),
    });
    Ok(true)
}

/// Puts the land being played into its owner's graveyard instead of onto the battlefield: its
/// cost to enter was not paid, so it never enters.
fn decline<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
) -> Result<(), Full> {
    if s.object(slot).zone() == Zone::Graveyard {
        return Ok(());
    }
    event::move_batch(
        s,
        t,
        sink,
        Bitboard::single(slot),
        Zone::Graveyard,
        Reason::Effect,
        Entry::default(),
    )
}

/// How the land being played in `slot` enters, before its replacements apply.
fn played<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Entry<L> {
    Entry {
        face: land_face(s, t, slot).expect("a land face"),
        controller: Some(s.turn().active()),
        ..Entry::default()
    }
}

/// The question of [`Pending::EnterPaying`]: while `picked` is `None`, whether to pay the cost
/// the land in `slot` enters only if paid; then the next object to pay it with.
pub(crate) fn paying_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    picked: Option<Bitboard<L::Slot>>,
) -> Result<Decision<L>, Full> {
    let player = s.turn().active();
    let (cost, _) = replacement::cost_to_enter(s, t, slot, played(s, t, slot), None)?
        .expect("a land that enters only if paid");
    let able = replacement::payable_with(s, t, player, slot, cost).unwrap_or(Bitboard::EMPTY);
    match picked {
        None => replacement::whether_to_enter(player, cost, able),
        Some(picked) => Ok(replacement::pick_to_enter(s, player, cost, able, picked)),
    }
}

/// Applies an answer to [`Pending::EnterPaying`]: a yes asks for the objects, and each object
/// picked pays once there are enough, before the land enters. A no, or a cost that cannot
/// be paid, puts the land into its owner's graveyard instead.
pub(crate) fn answer_paying<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    pay_life: bool,
    picked: Option<Bitboard<L::Slot>>,
    answer: (Option<Opt<L>>, Option<L::Slot>),
) -> Result<(), Full> {
    let player = s.turn().active();
    let (cost, _) = replacement::cost_to_enter(s, t, slot, played(s, t, slot), None)?
        .expect("a land that enters only if paid");
    let paying = match (picked, answer) {
        (None, (Some(Opt::Yes), _)) => Some(Bitboard::EMPTY),
        (Some(mut picked), (_, Some(object))) => {
            picked.insert(object);
            Some(picked)
        }
        _ => None,
    };
    let Some(picked) = paying else {
        return decline(s, t, sink, slot);
    };
    if !replacement::enough_to_enter::<L>(cost, picked) {
        s.ask(Pending::EnterPaying {
            slot,
            pay_life,
            picked: Some(picked),
        });
        return Ok(());
    }
    replacement::pay_to_enter(s, t, sink, slot, player, cost, picked)?;
    choose_or_enter(s, t, sink, slot, pay_life)
}

/// Puts the land being played onto the battlefield, or first asks for the value it chooses as
/// it enters ([`Pending::EnterChoosing`]).
fn choose_or_enter<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    pay_life: bool,
) -> Result<(), Full> {
    match crate::replacement::chosen_to_enter(s, t, slot, played(s, t, slot))? {
        Some(_) => {
            s.ask(Pending::EnterChoosing {
                slot,
                page: 0,
                pay_life,
            });
            Ok(())
        }
        None => enter_played(s, t, sink, slot, pay_life),
    }
}

/// The question of [`Pending::EnterChoosing`]: page `page` of the catalog the land being played
/// in `slot` chooses a value of as it enters, and whether a later page follows it
/// ([`catalog::entering_page`]).
///
/// Out of line: only a game with a land that chooses as it enters asks it.
#[inline(never)]
pub(crate) fn choosing_page<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    page: u8,
) -> Result<(Decision<L>, bool), Full> {
    let chosen = crate::replacement::chosen_to_enter(s, t, slot, played(s, t, slot))?;
    let chosen = chosen.expect("a land that chooses as it enters");
    let player = s.turn().active();
    let start = usize::from(page) * catalog::PAGE;
    catalog::entering_page(t, player, chosen, slot, start)
}

/// Moves the land being played from the zone it is in onto the battlefield, under the control
/// of the player playing it, who is the active player
/// (see [CR 305.3](https://yawgatog.com/resources/magic-rules/#R3053): "A player can’t play a land,
/// for any reason, if it isn't their turn.") and need not be its owner when a permission lets
/// them play it from exile. In a shared-deck game, a land played from the shared graveyard
/// gains that player as its owner. A land with an entry cost has been paid for by now.
pub(crate) fn enter_played<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    pay_life: bool,
) -> Result<(), Full> {
    let player = s.turn().active();
    let objects = Bitboard::single(slot);
    let mut entry = Entry {
        pay_life,
        cost_paid: true,
        ..played(s, t, slot)
    };
    if s.object(slot).owner() == Some(player) {
        entry.controller = None;
        event::move_batch(s, t, sink, objects, Zone::Battlefield, Reason::Play, entry)
    } else {
        event::move_batch_by(
            s,
            t,
            sink,
            player,
            objects,
            Zone::Battlefield,
            Reason::Play,
            entry,
        )
    }
}

/// The land cards in exile that `player` may play now under a permission to play them
/// ([CR 116.2a](https://yawgatog.com/resources/magic-rules/#R1162a)): "To play a land, a
/// player puts that land onto the battlefield from the zone it was in (usually that player's
/// hand)." Only a permission that says "play" counts: "cast" never plays a land
/// (see [CR 305.9](https://yawgatog.com/resources/magic-rules/#R3059): "If an object is both a
/// land and another card type, it can be played only as a land. It can't be cast as a
/// spell."). The caller has found that `player` may play a land now. Out of line: only a game
/// with a casting permission comes here.
#[cold]
#[inline(never)]
pub(crate) fn permitted_lands<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    let turn = s.turn().number();
    let mut lands = Bitboard::EMPTY;
    for p in s.cast_permissions() {
        if p.terms.plays_land
            && p.terms.player == player
            && p.terms.available_on(turn)
            && s.is_current(p.card)
            && s.object(p.card.slot).zone() == Zone::Exile
            && land_face(s, t, p.card.slot).is_some()
            && !crate::continuous::rule_change::prohibits_enter_from_zone(
                s,
                t,
                p.card.slot,
                Zone::Exile,
                Some(player),
            )
        {
            lands.insert(p.card.slot);
        }
    }
    lands
}

/// The land cards `player` may play under a rule change that lets them play lands from
/// another zone ([CR 116.2a]): "To play a land, a player puts that land onto the battlefield
/// from the zone it was in (usually that player's hand)." Each rule names its zone: their
/// graveyard's land cards, or the top card of their library if it is a land ("You may play
/// lands from the top of your library"). Short-circuits in one bitwise AND when no such rule
/// is in force for `player`. Out of line: only a game with such a rule comes here.
///
/// [CR 116.2a]: https://yawgatog.com/resources/magic-rules/#R1162a
#[cold]
#[inline(never)]
pub(crate) fn rule_lands<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Bitboard<L::Slot> {
    let in_force = s
        .rules_for(player)
        .common(t.rules_of(RuleKind::PlayLandsFrom));
    let mut lands = Bitboard::EMPTY;
    for zone in [Zone::Graveyard, Zone::Library] {
        if !in_force
            .iter()
            .any(|id| matches!(t.rule(id).what, Governed::PlayLandsFrom(z) if z == zone))
        {
            continue;
        }
        let cards = if zone == Zone::Library {
            s.library_cards_from_top(player).take(1).collect()
        } else {
            s.zone(ZoneKey::Of(player, zone))
        };
        lands |= cards.filter(|slot| {
            land_face(s, t, slot).is_some()
                && !crate::continuous::rule_change::prohibits_enter_from_zone(
                    s,
                    t,
                    slot,
                    zone,
                    Some(player),
                )
        });
    }
    lands
}

/// The land cards of `cards` that `player` may play as a resolving effect lets them, as
/// "you may play the exiled card" does ([`vellum_card::CastFace::Played`]): none unless it is
/// their turn and they have a land play left (see [CR 305.2]): "A player can normally play one
/// land during their turn; however, continuous effects may increase this number." (see
/// [CR 305.3]): "A player can't play a land, for any reason, if it isn't their turn." The
/// effect sets aside only the main-phase and empty-stack timing. Out of line: only a game
/// with such an effect comes here.
///
/// [CR 305.2]: https://yawgatog.com/resources/magic-rules/#R3052
/// [CR 305.3]: https://yawgatog.com/resources/magic-rules/#R3053
#[cold]
#[inline(never)]
pub(crate) fn playable_during_resolution<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cards: Bitboard<L::Slot>,
    player: Seat,
) -> Bitboard<L::Slot> {
    if player != s.turn().active()
        || crate::continuous::land_plays::land_plays_left(s, t, player) == 0
    {
        return Bitboard::EMPTY;
    }
    cards.filter(|slot| {
        let zone = s.object(slot).zone();
        land_face(s, t, slot).is_some()
            && !crate::continuous::rule_change::prohibits_enter_from_zone(
                s,
                t,
                slot,
                zone,
                Some(player),
            )
    })
}

/// `player` plays the land in `slot` while an effect resolves ([`playable_during_resolution`]
/// found it playable): it counts as their land play, and it is put onto the battlefield as a
/// land they play from their hand is ([CR 305.1]), without giving anyone priority. A land
/// that enters tapped unless its controller pays life asks them first, in the resolution.
///
/// [CR 305.1]: https://yawgatog.com/resources/magic-rules/#R3051
#[cold]
#[inline(never)]
pub(crate) fn play_during_resolution<L: Layout>(
    game: &mut crate::game::Game<'_, L>,
    resolution: &mut crate::resolution::Resolution<'_, L>,
    player: Seat,
    slot: L::Slot,
) -> Result<(), crate::card::Stop> {
    let (s, t) = (&*game.state, game.table);
    let face = land_face(s, t, slot).expect("a land face");
    let mut entry = Entry {
        face,
        controller: Some(player),
        ..Entry::default()
    };
    if let Some(life) = replacement::life_to_enter(s, t, slot, entry)?
        && crate::game::life::can_pay(s, t, player, life)
    {
        let pay = crate::card::Prompt::new(crate::card::Purpose::PayLife).count(u16::from(life));
        let about = Bitboard::single(slot);
        entry.pay_life = crate::interpret::choices::yes_no(game, resolution, player, pay, about)?;
    }
    game.state.count_land_played(player);
    let (s, t, sink) = (&mut *game.state, game.table, &mut *game.sink);
    let objects = Bitboard::single(slot);
    if s.object(slot).owner() == Some(player) {
        entry.controller = None;
        event::move_batch(s, t, sink, objects, Zone::Battlefield, Reason::Play, entry)?;
    } else {
        let (to, reason) = (Zone::Battlefield, Reason::Play);
        event::move_batch_by(s, t, sink, player, objects, to, reason, entry)?;
    }
    Ok(())
}
