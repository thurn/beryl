//! Drawing a card ([CR 121]).
//!
//! [CR 121]: https://yawgatog.com/resources/magic-rules/#R121
//!
//! Implements: CR 121

use vellum_card::{Amount, Players};

use crate::bitboard::Bitboard;
#[cfg(doc)]
use crate::card::Replaced;
use crate::card::{Ability, Stop};
use crate::continuous::rule_change;
use crate::decision::{Answers, Choice, Decision};
use crate::filter;
use crate::fixed::Full;
use crate::game::Game;
use crate::game::ending;
use crate::ids::Seat;
use crate::interpret::{self, Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::observation::Observation;
#[cfg(doc)]
use crate::replacement::event::Sink;
use crate::replacement::event::{Event, ReplacementKind};
use crate::replacement::{self, DrawReplacement};
use crate::resolution::Resolution;
use crate::state::TriggeredAbility;
use crate::state::{AbilityRef, Count, PendingTrigger, TriggerInfo, TurnStep, Zone, ZoneKey};
use crate::table::Capability;
use vellum_kernel::format::SimultaneousDraws;
use vellum_kernel::replacement::{self as card_replacement, Instead};
use vellum_kernel::{Number as _, UnsignedNumber as _};

/// A player draws cards, one at a time ([CR 121.2]): "If a player is instructed to draw multiple
/// cards, that player performs that many individual card draws." The event counts the cards
/// actually drawn, if any.
///
/// A replacement that refers to the number of cards drawn changes the whole instruction
/// first ([CR 121.2a]): "This modification occurs before considering any of the individual
/// card draws."
///
/// Each draw is offered first to the dredge abilities of cards in the player's graveyard
/// ([`replacement::dredge`]), which the player may choose one of, then to the replacement effects of
/// permanents ([`Replaced::Draw`], [`replacement::draw`]), an empty library or not (see [CR 614.11]):
/// "Some effects replace card draws. These effects are applied even if no cards could be drawn
/// because there are no cards in the affected player's library." What happens instead follows
/// the cards drawn before it ([`instead`]). Where it ends the game, the draws left are never
/// made. With no such permanent on the battlefield a draw reads no ability.
///
/// A card drawn remembers it until it leaves the hand or the turn ends, in a game with a card
/// that asks which cards were drawn this turn (`Memo::Drawn`). In a game with a card with
/// miracle, the first card a player draws each turn may be revealed as it is drawn, before the
/// next draw ([`crate::keywords::miracle::as_drawn`]).
///
/// Each card drawn is counted for the player this turn, and in their own draw step for that occurrence (see [CR 504.1]): "First, the active player draws a card." A replaced draw never happened
/// (see [CR 614.6]): "If an event is replaced, it never happens." Neither is a draw from an empty
/// library, which draws no card.
///
/// A draw a rule change says can't happen, as "Each opponent can't draw more than one card each
/// turn." says of a second one ([`rule_change::draws_allowed`]), is not made, and is offered to
/// no dredge ability or replacement effect (see [CR 614.17c]): "If an event can't happen, it can
/// only be replaced by a self-replacement effect (see rule 614.15). Other replacement and/or
/// prevention effects can't modify or replace it."
///
/// [CR 121.2]: https://yawgatog.com/resources/magic-rules/#R1212
/// [CR 121.2a]: https://yawgatog.com/resources/magic-rules/#R1212a
/// [CR 614.11]: https://yawgatog.com/resources/magic-rules/#R61411
/// [CR 504.1]: https://yawgatog.com/resources/magic-rules/#R5041
/// [CR 614.6]: https://yawgatog.com/resources/magic-rules/#R6146
/// [CR 614.17c]: https://yawgatog.com/resources/magic-rules/#R61417c
pub fn draw<L: Layout>(game: &mut Game<'_, L>, player: Seat, cards: L::Count) -> Result<(), Full> {
    let table_replacements = game.table.replaces_any();
    if table_replacements.replaces(ReplacementKind::DrawCount) {
        return draw_with_replaced_count(game, player, cards);
    }
    draw_cards(game, player, cards.to_u64())
}

/// Rewrites the instruction once and keeps that replacement history across all of its draws.
/// Only the draws that may happen are offered to the rewrite ([`rule_change::draws_allowed`]):
/// a draw that can't happen can't be replaced (see CR 614.17c).
#[cold]
#[inline(never)]
fn draw_with_replaced_count<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    cards: L::Count,
) -> Result<(), Full> {
    let cards = rule_change::draws_allowed(game.state, game.table, player, cards);
    let plan = replacement::draw_count(game, player, cards)?;
    plan.with_applied(game, |game| draw_cards(game, player, plan.cards))
}

/// Draws a count that has already been offered to replacements of the whole instruction.
fn draw_cards<L: Layout>(game: &mut Game<'_, L>, player: Seat, cards: u64) -> Result<(), Full> {
    let table_replacements = game.table.replaces_any();
    let dredge = game.table.can(Capability::Dredge);
    let remembers = game.table.can(Capability::DrawnMemo);
    let miracle = game.table.can(Capability::Miracle);
    let turn = game.state.turn();
    let in_draw_step = turn.step() == TurnStep::Draw && turn.active() == player;
    // Whether a rule change limits the player's draws: it is in force for the whole
    // instruction, while the cards it counts change with each draw.
    let limited = rule_change::limits_draws(game.state, game.table, player);
    // Without draw replacements or dredge, drawing past an empty library sets
    // `drew_from_empty` on the first empty draw and subsequent draws have no effect.
    let mut left = if !table_replacements.replaces(ReplacementKind::Draw) && !dredge {
        let limit = u64::try_from(game.state.library(player).len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        cards.min(limit)
    } else {
        cards
    };
    loop {
        let mut drawn: u64 = 0;
        let mut replaced = None;
        let mut dredged = false;
        while left > 0 {
            left -= 1;
            if limited
                && rule_change::draws_allowed(game.state, game.table, player, L::Count::ONE)
                    .is_zero()
            {
                continue;
            }
            // A dredge mills and moves cards, events of their own after the cards drawn
            // before it, so the draws so far are settled first.
            if dredge && !replacement::dredges(game.state, game.table, player).is_empty() {
                if drawn > 0 {
                    let cards = std::mem::take(&mut drawn);
                    game.settle(Event::Draw {
                        player,
                        cards: L::Count::try_from_u64(cards)
                            .expect("drawn cards fit in layout Count"),
                    })?;
                }
                if replacement::dredge(game, player)? {
                    dredged = true;
                    break;
                }
            }
            if game
                .state
                .replacing()
                .unwrap_or(table_replacements)
                .replaces(ReplacementKind::Draw)
            {
                replaced = replacement::draw(game, player)?;
                if replaced.is_some() {
                    break;
                }
            }
            let s = &mut *game.state;
            if let Some(slot) = s.draw(game.sink, player)? {
                drawn += 1;
                game.sink.note(Event::DrawCard { slot });
                if remembers {
                    s.remember_drawn(slot)?;
                }
                s.count(game.table, Count::CardsDrawn, player)?;
                if in_draw_step {
                    s.count(game.table, Count::DrewInDrawStep, player)?;
                }
                if miracle {
                    crate::keywords::miracle::as_drawn(game, player, slot)?;
                }
            } else {
                left = 0;
            }
        }
        if drawn > 0 {
            let cards = drawn;
            game.settle(Event::Draw {
                player,
                cards: L::Count::try_from_u64(cards).expect("drawn cards fit in layout Count"),
            })?;
        }
        if dredged {
            continue;
        }
        let Some(replacement) = replaced else {
            return Ok(());
        };
        instead(game, player, replacement)?;
        if game.state.outcome().is_some() {
            return Ok(());
        }
    }
}

/// Does what `replacement` has happen instead of `player`'s draw. "You" and "each opponent" in
/// it are read for the permanent's controller (see CR 109.5).
///
/// A replacement whose body is instructions carries them out as a resolution would
/// ([`interpret::instead_of_drawing`]), with the drawing player as "that player". A draw they
/// make is a modified event, to which this replacement does not apply again, while the others
/// still may (see [CR 614.5]): "A replacement effect doesn't invoke itself repeatedly; it gets only
/// one opportunity to affect an event or any modified events that may replace that event." So
/// it is recorded as applied ([`Sink::applied`]) while they run. A question they ask, such as
/// which card to discard, stops a run that may pause and is answered when it runs again
/// ([`crate::asking`]). A run that cannot pause, which a replacement no step could foresee
/// meets, takes each question's first answer.
///
/// [CR 614.5]: https://yawgatog.com/resources/magic-rules/#R6145
fn instead<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    replacement: DrawReplacement<L>,
) -> Result<(), Full> {
    let s = &*game.state;
    let named = |players| {
        let controller = replacement.controller;
        (s.players()).filter(move |who| filter::is_for(&players, who, controller))
    };
    // The card table holds only draw replacements the engine can do.
    match card_replacement::instead_of_drawing(replacement.ability) {
        Ok(Instead::Win(players)) => {
            let cause = replacement.cause(s, game.table);
            ending::win_for(game, named(players), cause);
        }
        Ok(Instead::Lose(players)) => {
            let cause = replacement.cause(s, game.table);
            ending::lose_for(game, named(players), cause);
        }
        Ok(Instead::Instructions) => {
            game.sink.applied.push(replacement.applied())?;
            let done = instructions(game, player, replacement);
            game.sink.applied.pop();
            done?;
        }
        Err(_) => {}
    }
    Ok(())
}

/// Carries out the instructions of `replacement` in place of `player`'s draw ([`instead`]).
fn instructions<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    replacement: DrawReplacement<L>,
) -> Result<(), Full> {
    let s = &*game.state;
    let source = replacement.permanent.into();
    // An ability of a card under a merged permanent is that card's, as its triggered
    // abilities are.
    let (card, face, index) = replacement.card(s, game.table);
    let of = PendingTrigger {
        of: AbilityRef {
            source: Some(source),
            card,
            face,
            ability: TriggeredAbility::own(index),
            controller: replacement.controller.into(),
        },
        info: TriggerInfo::default(),
        words: None,
        batch: Default::default(),
    };
    let answers: Option<&mut dyn Answers<L>> = if game.sink.asking.is_open() {
        None
    } else {
        // A resolution borrows its answer source for as long as the game: `FirstAnswer` has no
        // size, so leaking one allocates nothing.
        Some(Box::leak(Box::new(FirstAnswer)))
    };
    let mut resolution = Resolution::of_trigger(&of, replacement.ability).answered_by(answers);
    game.sink.enter_source(|| source);
    let flow = interpret::instead_of_drawing(game, &mut resolution, player);
    game.sink.leave();
    match flow {
        Ok(()) => Ok(()),
        Err(Stop::EndTurn | Stop::RestartGame) => {
            unreachable!("a draw replacement cannot end the turn or restart the game")
        }
        Err(Stop::Full(full)) => Err(full),
        // A question the record could not answer stops the run, to be asked; with no question
        // the game is over.
        Err(Stop::Pause) => match resolution.question.take() {
            Some(question) => Err(game.sink.asking.stop(question)),
            None => Ok(()),
        },
    }
}

/// The answer source of instructions run where nothing can pause ([`instructions`]): each
/// question's first answer.
struct FirstAnswer;

impl<L: Layout> Answers<L> for FirstAnswer {
    fn inline(&self) -> bool {
        true
    }

    fn answer(&mut self, _: Observation<'_, L>, _: &Decision<L>) -> Option<Choice> {
        Some(Choice(0))
    }
}

/// Whether `ability` has its controller win the game rather than draw a card, whatever its
/// condition: what a player may count on once that condition holds.
pub fn wins_instead_of_drawing(ability: &Ability) -> bool {
    card_replacement::replaces_draws(ability)
        && matches!(
            card_replacement::instead_of_drawing(ability),
            Ok(Instead::Win(Players::You))
        )
}

/// [`Effect::Draw`](vellum_card::Effect::Draw): "[Player] draws [count] cards" ([CR 121.1]): "A
/// player draws a card by putting the top card of their library into their hand." The outcome is
/// the cards drawn.
///
/// Several players draw in turn order. In a format whose players are dealt one card at a time
/// ([`SimultaneousDraws::OneAtATimeFromActivePlayer`]) they draw alternately instead, one card
/// each, starting with the first of them in turn order ([`alternately`]).
///
/// [CR 121.1]: https://yawgatog.com/resources/magic-rules/#R1211
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let count = run.scene().amount(count)?;
    let mut drawn = Bitboard::EMPTY;
    let drawers = run.in_turn_order(players);
    if run.game().table.format().simultaneous_draws() != SimultaneousDraws::Together
        && drawers.clone().nth(1).is_some()
    {
        return alternately(run, &drawers, count);
    }
    for player in drawers {
        let game = run.game();
        let hand = game.state.zone(ZoneKey::Of(player, Zone::Hand));
        draw(game, player, count)?;
        drawn |= game.state.zone(ZoneKey::Of(player, Zone::Hand)) & !hand;
    }
    Ok(Outcome::acted_on(run.state(), drawn))
}

/// `drawers`, two or more players in turn order, each draw `count` cards one at a time in turn,
/// by the shared-deck format's rule: "Whenever multiple players are drawing cards
/// simultaneously, they are dealt one at a time, starting with the active player". Each card
/// is a draw of its own, so a per-card replacement or trigger sees one card at a time.
/// Rewrite each player's instruction before dealing any cards. The outcome is the cards
/// drawn. Out of line: only that format reaches it.
#[cold]
#[inline(never)]
fn alternately<L: Layout>(
    run: &mut Run<'_, '_, L>,
    drawers: &(impl Iterator<Item = Seat> + Clone),
    count: L::Count,
) -> Result<Outcome<L>, Full> {
    if run
        .game()
        .table
        .replaces_any()
        .replaces(ReplacementKind::DrawCount)
    {
        return deal_alternately::<L, true>(run, drawers, count);
    }
    deal_alternately::<L, false>(run, drawers, count)
}

/// Specialize the shared-deck loop so decks without draw-count replacements keep the
/// ordinary dealing path.
#[cold]
#[inline(never)]
fn deal_alternately<L: Layout, const REWRITE: bool>(
    run: &mut Run<'_, '_, L>,
    drawers: &(impl Iterator<Item = Seat> + Clone),
    count: L::Count,
) -> Result<Outcome<L>, Full> {
    let mut drawn = Bitboard::EMPTY;
    let mut plans = [const { None }; Seat::BOTH.len()];
    let mut rounds = count.to_u64();
    if REWRITE {
        for player in drawers.clone() {
            let game = run.game();
            let count = rule_change::draws_allowed(game.state, game.table, player, count);
            let plan = replacement::draw_count(game, player, count)?;
            rounds = rounds.max(plan.cards);
            plans[player.index()] = Some(plan);
        }
    } else if !run
        .game()
        .table
        .replaces_any()
        .replaces(ReplacementKind::Draw)
        && !run.game().table.can(Capability::Dredge)
    {
        let max_lib = drawers
            .clone()
            .map(|p| u64::try_from(run.state().library(p).len()).unwrap_or(u64::MAX))
            .max()
            .unwrap_or(0);
        rounds = rounds.min(max_lib.saturating_add(1));
    }
    for round in 0..rounds {
        for player in drawers.clone() {
            let game = run.game();
            let zone = ZoneKey::Of(player, Zone::Hand);
            let hand = game.state.zone(zone);
            if REWRITE {
                let plan = plans[player.index()]
                    .as_ref()
                    .expect("a plan for each drawer");
                if round >= plan.cards {
                    continue;
                }
                plan.with_applied(game, |game| draw_cards(game, player, 1))?;
            } else {
                draw_cards(game, player, 1)?;
            }
            drawn |= game.state.zone(zone) & !hand;
            if game.state.outcome().is_some() {
                return Ok(Outcome::acted_on(game.state, drawn));
            }
        }
    }
    Ok(Outcome::acted_on(run.state(), drawn))
}
