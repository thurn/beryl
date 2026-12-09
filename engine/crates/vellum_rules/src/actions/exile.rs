//! Exile ([CR 701.13](https://yawgatog.com/resources/magic-rules/#R70113)).
//!
//! Implements: CR 701.13, CR 702.85a

use vellum_card::{Effect, ExileMatch, Objects, Players, Types};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement::event::Reason;
use crate::state::ObjectRef;
use crate::state::Zone;
use crate::{stack, zones};
use vellum_kernel::reference::Library;

/// Exiles a set of objects simultaneously
/// ([CR 701.13a](https://yawgatog.com/resources/magic-rules/#R70113a)): "To exile an object,
/// move it to the exile zone from wherever it is." A spell among them leaves the stack
/// without resolving. `player`, who performs the instruction, takes those that leave a shared
/// library or graveyard.
pub fn exile<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    objects: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let rest = stack::unstack(game, objects, Zone::Exile)?;
    zones::move_all_by(game, player, rest, Zone::Exile, Reason::Exile)
}

type ExiledCards<L> = <L as Layout>::Queue<ObjectRef<L>, 128>;

/// Exiles a library's top cards one at a time, including the first one that matches
/// `stop` ([CR 702.85a]): "exile cards from the top of your library until you exile a
/// nonland card whose mana value is less than this spell’s mana value." The cards retain
/// their new identities in exile so later instructions can recognize them.
///
/// [CR 702.85a]: https://yawgatog.com/resources/magic-rules/#R70285a
pub(crate) fn from_top_until<L: Layout>(
    game: &mut Game<'_, L>,
    player: Seat,
    stop: impl Fn(&Game<'_, L>, L::Slot) -> bool,
) -> Result<(ExiledCards<L>, Option<L::Slot>), Full> {
    let mut cards = ExiledCards::<L>::default();
    loop {
        let Some(slot) = game.state.library_cards_from_top(player).next() else {
            return Ok((cards, None));
        };
        let card = game.state.object_ref(slot);
        zones::move_to_by(game, player, card, Zone::Exile, Reason::Exile)?;
        if game.state.object(slot).zone() == Zone::Exile {
            cards.push(game.state.object_ref(slot))?;
            if stop(game, slot) {
                return Ok((cards, Some(slot)));
            }
        } else if game.state.card_in(card, Library).is_some() {
            return Ok((cards, None));
        }
    }
}

/// [`Effect::Exile`](vellum_card::Effect::Exile): "Exile [objects]" (CR 701.13a). The outcome
/// is the cards that are in exile.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let objects = run.elsewhere_than(objects, Zone::Exile);
    if objects.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(objects)?;
    let found = run.with_piles(objects);
    let taker = run.taker();
    exile(run.game(), taker, objects)?;
    Ok(run.now_in(found, Zone::Exile))
}

/// [`Effect::ExileUntil`]: "exile cards from the top of [player]'s library until you exile
/// [a matching card]", then an instruction on that card. Runs `when_found` on the matching
/// card, then makes the outcome the exiled cards that are still in exile, with the
/// triggering spell where it was exiled too ([CR 702.85a]): "all cards exiled this way that weren’t cast".
///
/// [CR 702.85a]: https://yawgatog.com/resources/magic-rules/#R70285a
pub(crate) fn until_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    matching: ExileMatch,
    when_found: &'static Effect,
) -> Result<Outcome<L>, Stop> {
    let Some(player) = run.one(player) else {
        return Ok(Outcome::NOTHING);
    };
    let mut original = None;
    let (cards, found) = match matching {
        ExileMatch::ManaValueBelow { filter, below } => {
            let below = run.scene().value(below)?;
            let (game, resolving) = run.resolving();
            let words = resolving.words(game);
            let you = resolving.entry.controller();
            let x = resolving.entry.x;
            from_top_until(game, player, |game, slot| {
                i64::try_from(game.state.mana_value(game.table, slot)).unwrap_or(i64::MAX) < below
                    && filter.matches_x(
                        game.state,
                        game.table,
                        slot,
                        you,
                        &words,
                        vellum_kernel::UnsignedNumber::to_u32_saturating(x),
                    )
            })?
        }
        ExileMatch::SharesTypeWithTriggeringSpell => {
            let types = triggering_spell_types(run);
            original = instruction(run, Objects::TriggeredOnIn(Zone::Stack))?
                .objects
                .sole()
                .map(|slot| run.state().object_ref(slot));
            from_top_until(run.game(), player, |game, slot| {
                game.state.types(game.table, slot).intersects(types)
            })?
        }
    };
    if let Some(found) = found {
        run.carry_out_after(
            Outcome::acted_on(run.state(), Bitboard::single(found)),
            when_found,
        )?;
    }
    let s = run.state();
    Ok(Outcome::acted_on(
        run.state(),
        cards
            .iter()
            .copied()
            .chain(original)
            .filter_map(|card| s.current(card))
            .map(|card| card.reference().slot)
            .collect(),
    ))
}

/// The types of the spell the ability triggered on, read as it is on the stack or as it
/// last was there (see [CR 608.2h]): "if it’s no longer in that zone ... the effect uses the
/// object’s last known information."
///
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
fn triggering_spell_types<L: Layout>(run: &Run<'_, '_, L>) -> Types {
    let scene = run.scene();
    let Some(spell) = scene.subject.info.object else {
        return Types::NONE;
    };
    let s = scene.s;
    match s.spell(spell) {
        Some(on_stack) => s.types(scene.t, on_stack.slot()),
        None => (s.departed_spell(spell)).map_or(Types::NONE, |known| known.types),
    }
}
