//! Starting the game: deck slots, who plays first, and the London mulligan (see CR 103).
//!
//! Implements: CR 103.1, CR 103.5, CR 800.6

use vellum_card::Types;
use vellum_kernel::format::{Mulligan, SimultaneousDraws};

use crate::decision::{Answers, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::scratch::Scratch;
use crate::state::{MulliganStatus, Pending, State, Zone, ZoneKey};
use crate::table::{Capability, GameTable};
use crate::turn;
use crate::zone::Place;
use vellum_kernel::reference::{CardIn, Hand};

/// Settles the starting player, then asks who reveals a companion
/// ([`super::companion::ask_first`]) or deals the opening hands.
///
/// [CR 103.1](https://yawgatog.com/resources/magic-rules/#R1031): "The player chosen to take
/// the first turn is the starting player."
///
/// [CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035): "Each player draws a number
/// of cards equal to their starting hand size, which is normally seven."
pub(crate) fn set_starting_player<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    starting: Seat,
) -> Result<(), Full> {
    s.set_starting_player(starting);
    if super::companion::ask_first(s, t) {
        return Ok(());
    }
    deal(s, t, sink)
}

/// Deals each player's opening hand in turn order and opens the mulligans. When the format
/// deals simultaneous draws one at a time, cards alternate from the starting player.
pub(crate) fn deal<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let opening_hand = t.format().opening_hand();
    match t.format().simultaneous_draws() {
        SimultaneousDraws::Together => {
            for player in turn_order(s) {
                s.draw_n(sink, player, opening_hand)?;
            }
        }
        SimultaneousDraws::OneAtATimeFromActivePlayer => {
            for _ in 0..opening_hand {
                for player in turn_order(s) {
                    s.draw(sink, player)?;
                }
            }
        }
    }
    s.ask(Pending::Mulligans);
    Ok(())
}

/// Whether `player`'s current opening hand qualifies for a free mulligan under `t.format()`:
/// the format allows free redraws (`Mulligan::LondonWithFreeRedraw`), the player has taken no
/// regular mulligan, and the hand has fewer than two land cards or fewer than two nonland cards.
pub(crate) fn may_free_mulligan<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> bool {
    if t.format().mulligan() != Mulligan::LondonWithFreeRedraw || s.player(player).mulligans() > 0 {
        return false;
    }
    let hand = s.zone(ZoneKey::Of(player, Zone::Hand));
    let lands = hand
        .filter(|slot| s.copiable(slot).types(t).contains(Types::LAND))
        .count();
    let nonlands = hand.count() - lands;
    lands < 2 || nonlands < 2
}

/// The players in turn order from the starting player
/// ([CR 103.1](https://yawgatog.com/resources/magic-rules/#R1031)): "The game's default turn
/// order begins with the starting player and proceeds clockwise."
pub(crate) fn turn_order<L: Layout>(s: &State<L>) -> impl Iterator<Item = Seat> + Clone + use<L> {
    s.players_in_turn_order_from(s.turn().starting_player(), s.players())
}

/// Records a keep, mulligan, or free mulligan declaration. A player who keeps after taking
/// regular mulligans then puts that many cards on the bottom ([`keep`]). Taking a free mulligan
/// reveals the hand to every player so the opponent can see it qualifies before declaring.
pub(crate) fn declare<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
    player: Seat,
    choice: Opt<L>,
) -> Result<(), Full> {
    match choice {
        Opt::Keep => keep(s, player),
        Opt::Mulligan => s.declare_mulligan(player),
        Opt::FreeMulligan => {
            for &slot in s.hand_by_definition(player).iter() {
                s.reveal(&mut x.events, player, slot);
            }
            s.declare_free_mulligan(player);
        }
        Opt::Pass
        | Opt::PlayLand(_)
        | Opt::Play
        | Opt::Draw
        | Opt::Trigger(_)
        | Opt::Yes
        | Opt::No
        | Opt::Done
        | Opt::Attack { .. }
        | Opt::AttackAll(_)
        | Opt::Defender(_)
        | Opt::AttackPlayer(_)
        | Opt::Block(_)
        | Opt::Lethal(_)
        | Opt::Cast { .. }
        | Opt::Activate { .. }
        | Opt::Mana { .. }
        | Opt::Pool(_)
        | Opt::ConvokeHybrid { .. }
        | Opt::Number(_)
        | Opt::Plan(_)
        | Opt::Player(_)
        | Opt::Ability(_)
        | Opt::Object(_)
        | Opt::TurnFaceUp(_)
        | Opt::Companion => {
            unreachable!("KeepOrMulligan offers only Keep, Mulligan or FreeMulligan")
        }
    }
    finish_if_kept(s, t, x, a)
}

/// Keeps a player's hand, leaving them a card to put on the bottom for each mulligan taken.
///
/// [CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035) has a player who takes a
/// mulligan draw a new hand, "then [put] a number of those cards equal to the number of
/// times that player has taken a mulligan on the bottom of their library in any order", and
/// "Once a player chooses not to take a mulligan, the remaining cards become that player's
/// opening hand." Here the player looks at the whole hand and declares first, and puts cards on
/// the bottom only once they keep, as Arena and tournament play do. Nothing anyone can see
/// differs: a hand mulliganed again is shuffled away whole, bottomed cards included, and the
/// bottomed cards are hidden either way.
///
/// In a multiplayer game the first mulligan is free ([`State::counted_mulligans`]), by
/// [CR 800.6](https://yawgatog.com/resources/magic-rules/#R8006): "the first mulligan a player
/// takes doesn’t count toward the number of cards that player will put on the bottom of their
/// library or the number of mulligans that player may take."
fn keep<L: Layout>(s: &mut State<L>, player: Seat) {
    // More cards than a byte counts are more than any number of mulligans.
    let hand = u8::try_from(s.hand_size(player)).unwrap_or(u8::MAX);
    s.keep_hand(player, s.counted_mulligans(player).min(hand));
}

/// Puts one card from a player's hand on the bottom of their library after a mulligan.
pub(crate) fn put_on_bottom<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
    player: Seat,
    card: CardIn<Hand, L>,
) -> Result<(), Full> {
    s.move_object(&mut x.events, card.slot(), Zone::Library, Place::Bottom)?;
    s.count_bottomed(player);
    finish_if_kept(s, t, x, a)
}

/// When both players have kept their hands, starts the first turn. After a restart, the
/// carried cards may ask replacement questions as they enter, and in a game with a card that
/// acts from an opening hand (see CR 103.6) each player is asked about their opening hand:
/// both run as a step's paused turn-based actions do, with the step-action record.
fn finish_if_kept<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
) -> Result<(), Full> {
    if !advance_mulligans(s, t, &mut x.events)? {
        return Ok(());
    }
    if s.restarted() || t.can(Capability::OpeningHand) {
        return turn::paused_step::step_actions(s, t, x, a);
    }
    turn::begin_turn(s, t, &mut x.events)
}

/// Runs the London mulligan until a player must answer or every player has kept.
///
/// [CR 103.5](https://yawgatog.com/resources/magic-rules/#R1035): "First, the starting player
/// declares whether they will take a mulligan. Then each other player in turn order does the
/// same. Once each player has made a declaration, all players who decided to take mulligans do
/// so at the same time. To take a mulligan, a player shuffles the cards in their hand back
/// into their library, draws a new hand of cards equal to their starting hand size, then puts
/// a number of those cards equal to the number of times that player has taken a mulligan on
/// the bottom of their library in any order. ... This process is then repeated until no
/// player takes a mulligan. A player can take mulligans until their opening hand would be zero
/// cards, after which they may not take further mulligans."
fn is_mulliganing<L: Layout>(s: &State<L>, player: Seat) -> bool {
    matches!(
        s.player(player).mulligan(),
        MulliganStatus::WillMulligan | MulliganStatus::WillFreeMulligan
    )
}

fn advance_mulligans<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<bool, Full> {
    let format = t.format();
    let opening_hand = format.opening_hand();
    let order = turn_order(s);
    loop {
        for p in order.clone() {
            if s.player(p).mulligan() == MulliganStatus::Undeclared
                && s.counted_mulligans(p) >= opening_hand
            {
                keep(s, p);
            }
        }
        if next_to_answer(s).is_some() {
            return Ok(false);
        }
        if !order.clone().any(|p| is_mulliganing(s, p)) {
            s.settle_question();
            return Ok(true);
        }
        if s.shares_zones() {
            for p in order.clone() {
                if is_mulliganing(s, p) {
                    s.return_opening_hand(sink, p)?;
                }
            }
            s.shuffle_library(s.turn().starting_player())?;
            match format.simultaneous_draws() {
                SimultaneousDraws::Together => {
                    for p in order.clone() {
                        if is_mulliganing(s, p) {
                            s.draw_n(sink, p, opening_hand)?;
                        }
                    }
                }
                SimultaneousDraws::OneAtATimeFromActivePlayer => {
                    for _ in 0..opening_hand {
                        for p in order.clone() {
                            if is_mulliganing(s, p) {
                                s.draw(sink, p)?;
                            }
                        }
                    }
                }
            }
            for p in order.clone() {
                match s.player(p).mulligan() {
                    MulliganStatus::WillMulligan => s.count_mulligan(p),
                    MulliganStatus::WillFreeMulligan => s.finish_free_mulligan(p),
                    MulliganStatus::Undeclared | MulliganStatus::Kept => {}
                }
            }
        } else {
            for p in order.clone() {
                match s.player(p).mulligan() {
                    MulliganStatus::WillMulligan => {
                        s.shuffle_opening_hand(sink, p)?;
                        s.draw_n(sink, p, opening_hand)?;
                        s.count_mulligan(p);
                    }
                    MulliganStatus::WillFreeMulligan => {
                        s.shuffle_opening_hand(sink, p)?;
                        s.draw_n(sink, p, opening_hand)?;
                        s.finish_free_mulligan(p);
                    }
                    MulliganStatus::Undeclared | MulliganStatus::Kept => {}
                }
            }
        }
    }
}

/// Who answers the open mulligan question, and whether it is a bottom pick.
pub(crate) fn mulligan_question<L: Layout>(s: &State<L>) -> (Seat, bool) {
    next_to_answer(s).unwrap_or((s.turn().starting_player(), false))
}

/// The player in turn order who still has a mulligan question to answer, and whether it is a
/// bottom pick. Bottom picks come first: they finish the hand just kept.
fn next_to_answer<L: Layout>(s: &State<L>) -> Option<(Seat, bool)> {
    let mut order = turn_order(s);
    if let Some(p) = order.clone().find(|&p| s.player(p).to_bottom() > 0) {
        return Some((p, true));
    }
    order
        .find(|&p| s.player(p).mulligan() == MulliganStatus::Undeclared)
        .map(|p| (p, false))
}
