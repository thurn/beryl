//! Tap and untap ([CR 701.26](https://yawgatog.com/resources/magic-rules/#R70126)).
//!
//! Implements: CR 701.26

use vellum_card::{Amount, Objects, Players};

use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event;
use crate::resolution::Resolution;
use crate::state::ObjectMarks;
use vellum_kernel::reference::{Permanent, Permanents};

/// Taps a permanent ([CR 701.26a](https://yawgatog.com/resources/magic-rules/#R70126a)): "To
/// tap a permanent, turn it sideways from an upright position. Only untapped permanents can
/// be tapped."
#[inline]
pub fn tap<L: Layout>(game: &mut Game<'_, L>, permanent: Permanent<L>) -> Result<(), Full> {
    event::set_tapped(game.state, game.table, game.sink, permanent, true)
}

/// Taps the untapped permanents named by the instruction.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let mut left = run.permanents(objects);
    let mut tapped = Bitboard::EMPTY;
    while let Some(permanent) = run.state().next_permanent(&mut left) {
        if !run.state().object(permanent.slot()).is_tapped() {
            tap(run.game(), permanent)?;
            tapped.insert(permanent.slot());
        }
    }
    Ok(Outcome::acted_on(run.state(), tapped))
}

/// [`Effect::SkipNextUntap`](vellum_card::Effect::SkipNextUntap): "[permanents] don't untap
/// during their controller's next untap step", a mark on each permanent the instruction names
/// that the untap step reads (`turn`'s `skip_marked_untaps`). A second such effect before
/// that step adds nothing: the permanent still skips one untap step. The outcome is the
/// permanents marked.
#[cold]
#[inline(never)]
pub(crate) fn skip_next_untap_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let mut left = run.permanents(objects);
    let mut marked = Bitboard::EMPTY;
    while let Some(permanent) = run.state().next_permanent(&mut left) {
        let slot = permanent.slot();
        run.game().state.mark(slot, ObjectMarks::SKIPS_NEXT_UNTAP)?;
        marked.insert(slot);
    }
    Ok(Outcome::acted_on(run.state(), marked))
}

/// Untaps a permanent ([CR 701.26b](https://yawgatog.com/resources/magic-rules/#R70126b)):
/// "To untap a permanent, rotate it back to the upright position from a sideways position.
/// Only tapped permanents can be untapped."
#[inline]
pub fn untap<L: Layout>(game: &mut Game<'_, L>, permanent: Permanent<L>) -> Result<(), Full> {
    event::untap(game.state, game.table, game.sink, permanent)
}

/// `player` untaps up to `n` of `permanents`, of their choice, whoever controls them: "untap
/// up to two lands". Untapping an untapped permanent does nothing (CR 701.26b: "Only tapped
/// permanents can be untapped"), so only tapped ones are offered. Returns those untapped.
pub fn untap_up_to<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    permanents: Permanents<L>,
    n: L::Count,
) -> Result<Bitboard<L::Slot>, Stop> {
    use vellum_kernel::UnsignedNumber as _;
    let s = &*game.state;
    let tapped = permanents.slots().filter(|slot| s.object(slot).is_tapped());
    let prompt = Prompt::new(Purpose::Untap).most(u16::try_from(n.to_u64()).unwrap_or(u16::MAX));
    let chosen = choices::pick_up_to(
        game,
        resolution,
        player,
        tapped,
        0,
        n.to_u32_saturating(),
        prompt,
    )?;
    untap_selected(game, chosen)?;
    Ok(chosen)
}

/// Untaps every named permanent: "Only tapped permanents can be untapped" ([CR 701.26b]).
///
/// [CR 701.26b]: https://yawgatog.com/resources/magic-rules/#R70126b
pub(crate) fn untap_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let permanents = run.permanents(objects).slots();
    let (game, _) = run.resolving();
    let tapped = permanents.filter(|slot| game.state.object(slot).is_tapped());
    untap_selected(game, tapped)?;
    Ok(Outcome::acted_on(run.state(), tapped))
}

fn untap_selected<L: Layout>(game: &mut Game<'_, L>, slots: Bitboard<L::Slot>) -> Result<(), Full> {
    // In battlefield order, never slot order: the untaps' events are seen in this order.
    let ordered = game.state.in_game_order(game.table, slots)?;
    for &slot in ordered.as_slice() {
        if let Some(permanent) = game.state.permanent_at(slot) {
            untap(game, permanent)?;
        }
    }
    Ok(())
}

/// [`Effect::UntapUpTo`](vellum_card::Effect::UntapUpTo): "[Player] untaps up to [count]
/// [permanents]" (CR 701.26b), chosen as the instruction is reached
/// (see [CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)). The outcome is the
/// permanents untapped.
pub(crate) fn untap_up_to_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
    permanents: Objects,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    let mut untapped = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let permanents = run.permanents(permanents);
        let (game, resolution) = run.resolving();
        untapped |= untap_up_to(game, resolution, player, permanents, count)?;
    }
    Ok(Outcome::acted_on(run.state(), untapped))
}
