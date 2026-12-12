//! Life ([CR 119](https://yawgatog.com/resources/magic-rules/#R119)): gaining and losing it.
//!
//! Implements: CR 119

use vellum_kernel::Number as _;

use vellum_card::{Amount, Players};

use crate::bitboard::Bitboard;
use crate::continuous::rule_change;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::EventKind;
use crate::state::{Count, State, TurnFlag};
use crate::table::{Capability, GameTable};

/// A player gains life ([CR 119.3](https://yawgatog.com/resources/magic-rules/#R1193)): "If an
/// effect causes a player to gain life or lose life, that player's life total is adjusted
/// accordingly." Nothing happens to a player whose life total can't change or who can't gain
/// life ([`rule_change::life_can_rise`]): there is no life gain event for a replacement effect
/// or a trigger to see ([CR 119.7]): "a replacement effect that would replace a life gain event
/// affecting that player won't do anything." The spell or ability that would have them gain
/// life still resolves, and its other instructions happen.
///
/// [CR 119.7]: https://yawgatog.com/resources/magic-rules/#R1197
#[inline]
pub fn gain<L: Layout>(game: &mut Game<'_, L>, player: Seat, amount: L::Life) -> Result<(), Full> {
    if game.table.can(Capability::LifeGainRules) {
        return gain_with_rules(game, player, amount);
    }
    let e = game.state.gain_life(player, amount)?;
    game.settle(e)
}

/// Checks whether another rule prevents the gain, then records any gain before triggers read it.
/// CR 119.9: "If a player gains 0 life, no life gain event has occurred".
#[cold]
#[inline(never)]
fn gain_with_rules<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    amount: L::Life,
) -> Result<(), Full> {
    if !rule_change::life_can_rise(game.state, game.table, player) {
        return Ok(());
    }
    let e = game.state.gain_life(player, amount)?;
    if amount > L::Life::ZERO {
        game.state
            .flag_turn(game.table, TurnFlag::LifeGained, player);
    }
    game.settle(e)
}

/// A player loses life (CR 119.3), or nothing happens if their life total can't change
/// ([CR 119.8]): "If an effect says that a player can't lose life, that player can't make an
/// exchange such that the player's life total would become lower".
///
/// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
#[inline]
pub fn lose<L: Layout>(game: &mut Game<'_, L>, player: Seat, amount: L::Life) -> Result<(), Full> {
    if !rule_change::life_can_change(game.state, game.table, player) {
        return Ok(());
    }
    let e = game.state.lose_life(player, amount)?;
    note_life_lost(game.state, game.table, player, amount)?;
    game.settle(e)
}

/// Adds `amount` to the life `player` lost this turn, in a game with a card that reads it
/// (`vellum_kernel`'s `Capability::LifeLost`), and in a game with speed lets it raise the
/// active player's ([`super::speed::lost_life`]): life lost to an effect, to damage
/// (see [CR 120.3a]): "Damage dealt to a player by a source without infect causes that player
/// to lose that much life." and by paying it ([CR 119.4]) all count. Every game without such a
/// card pays one test of its capabilities.
///
/// [CR 120.3a]: https://yawgatog.com/resources/magic-rules/#R1203a
/// [CR 119.4]: https://yawgatog.com/resources/magic-rules/#R1194
#[inline]
pub(crate) fn note_life_lost<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    amount: impl vellum_kernel::Number,
) -> Result<(), Full> {
    if t.can_either(Capability::LifeLost, Capability::Speed) {
        note_life_lost_cold(s, t, player, amount.to_i64())?;
    }
    Ok(())
}

/// [`note_life_lost`] for damage dealt to `player`, in a game whose table has
/// `Capability::LifeLost` or `Capability::Speed`: adds the life lost, and returns whether a "whenever a player loses
/// life" trigger must now be matched for it, once the damage event has settled ([`lost`]).
/// Combat damage is not: all the combat damage of a step is one life loss for each player, which
/// the combat damage step matches after it is dealt (see CR 510.2).
#[cold]
#[inline(never)]
pub(crate) fn lost_to_damage<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    amount: L::Count,
    combat: bool,
) -> Result<bool, Full> {
    note_life_lost_cold(s, t, player, amount.to_i64())?;
    Ok(!combat && !amount.is_zero() && t.listens_anywhere().hears(EventKind::LifeLost))
}

/// Matches the "whenever a player loses life" triggers for `player` losing `amount` life to
/// damage, which no [`crate::replacement::event::Event::LifeLoss`] says. Life lost to an effect
/// or to a payment is matched from its own event.
#[cold]
#[inline(never)]
pub(crate) fn lost<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    amount: impl vellum_kernel::Number,
) -> Result<(), Full> {
    let amount = L::Life::try_from_i64(amount.to_i64()).ok_or(Full::here())?;
    crate::stack::trigger::life_lost(s, t, player, amount)
}

#[cold]
#[inline(never)]
fn note_life_lost_cold<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: Seat,
    amount: i64,
) -> Result<(), Full> {
    if amount > 0 {
        let by = L::Count::try_from_i64(amount).ok_or(Full::here())?;
        s.count_by(t, Count::LifeLost, player, by)?;
        if t.can(Capability::Speed) {
            super::speed::lost_life(s, t, player)?;
        }
    }
    Ok(())
}

/// Whether `player` can pay `amount` life: they have that much ([`State::has_life_to_pay`],
/// [CR 119.4]), and their life total can change ([CR 119.8]): "a cost that involves having that
/// player pay life can't be paid." Every rule that asks whether life can be paid asks here.
///
/// [CR 119.4]: https://yawgatog.com/resources/magic-rules/#R1194
/// [CR 119.8]: https://yawgatog.com/resources/magic-rules/#R1198
#[inline]
pub(crate) fn can_pay<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, amount: u8) -> bool {
    s.has_life_to_pay(player, amount) && (amount == 0 || rule_change::life_can_change(s, t, player))
}

/// [`can_pay`] for an amount of life a resolving effect has worked out, which may be more than
/// a printed cost holds: cumulative upkeep's for each age counter.
pub(crate) fn can_pay_total<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    amount: L::Life,
) -> bool {
    amount.is_zero()
        || (s.player(player).life() >= amount && rule_change::life_can_change(s, t, player))
}

/// [`Effect::GainLife`](vellum_card::Effect::GainLife): "[Player] gains [amount] life." The
/// outcome is the life gained.
pub(crate) fn gain_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    amount: Amount,
) -> Result<Outcome<L>, Full> {
    let amount: L::Life = run
        .scene()
        .amount(amount)?
        .to_layout()
        .ok_or(Full::here())?;
    change(
        run,
        players,
        |game, player| gain(game, player, amount),
        amount.is_zero(),
    )
}

/// [`Effect::LoseLife`](vellum_card::Effect::LoseLife): "[Player] loses [amount] life." The
/// outcome is the life lost.
pub(crate) fn lose_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    amount: Amount,
) -> Result<Outcome<L>, Full> {
    let amount = L::Life::try_from_i64(run.scene().value(amount)?.max(0)).ok_or(Full::here())?;
    change(
        run,
        players,
        |game, player| lose(game, player, amount),
        amount.is_zero(),
    )
}

/// Each of `players` gains or loses `amount` life with `change`, in turn order (see CR 101.4).
/// None of it is no event.
fn change<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    change: impl Fn(&mut Game<'_, L>, Seat) -> Result<(), Full>,
    zero: bool,
) -> Result<Outcome<L>, Full> {
    if zero {
        return Ok(Outcome::NOTHING);
    }
    let mut total = 0_u64;
    for player in run.in_turn_order(players) {
        let game = run.game();
        let before = game.state.player(player).life();
        change(game, player)?;
        let diff = vellum_kernel::Number::to_i64(game.state.player(player).life())
            .abs_diff(vellum_kernel::Number::to_i64(before));
        total += diff;
    }
    Outcome::of(
        Bitboard::EMPTY,
        u32::try_from(total).map_err(|_| Full::here())?,
    )
}
