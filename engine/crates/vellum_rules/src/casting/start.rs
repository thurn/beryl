//! Casting spells ([CR 601](https://yawgatog.com/resources/magic-rules/#R601)) as an effect
//! allows: at once, while the effect resolves, or later, by a permission
//! ([CR 601.3](https://yawgatog.com/resources/magic-rules/#R6013): "A player can begin to
//! cast a spell only if a rule or effect allows that player to cast it and no rule or effect
//! prohibits that player from casting it."). A permission is an entry of the Effects store
//! on the card (`vellum_kernel`'s contract, "Stores"), and its terms become entries on the
//! spell as it is cast.
//!
//! Implements: CR 608.2g

use vellum_card::{Amount, CastFace, CastTerms, Objects, OptionKind, PermitStatus, Players};
use vellum_kernel::reference::Spell;

use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose, Stop};
use crate::continuous::layers;
use vellum_card::FaceIx;

use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run, no_primitive};
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Cause, StackIx};
use crate::resolution::Resolution;
use crate::state::{
    Continuous, CostChange, Duration, Memo, MoveReplacement, ObjectRef, Pending, Permission,
    Permitted, State,
};
use crate::table::{Capability, GameTable};

use super::costs::From;
use super::legal::special::{face_down_casts, transformed_casts};
use super::legal::{Situation, cast_options, split_second};
use super::steps;

/// Offers `player` one cast from `cards` during the resolution, with the option to decline.
/// Returns the slot of the spell cast, if any.
///
/// Under [CR 608.2g], "If an effect specifically instructs or allows a player to cast a
/// spell during resolution, they do so by following the steps in rules 601.2a-i, except no
/// player receives priority after it's cast."
///
/// [CR 608.2g]: https://yawgatog.com/resources/magic-rules/#R6082g
///
/// # Errors
///
/// Returns [`Stop::Pause`] for an unanswered choice and [`Stop::Full`] at a capacity limit.
pub fn offer<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    cards: Bitboard<L::Slot>,
    player: Seat,
    free: bool,
) -> Result<Option<L::Slot>, Stop> {
    offer_spell(
        game,
        resolution,
        cards,
        player,
        free,
        None,
        false,
        CastFace::Up,
    )
}

#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face an option would cast"
)]
fn offer_spell<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    cards: Bitboard<L::Slot>,
    player: Seat,
    free: bool,
    below: Option<i64>,
    copy: bool,
    face: CastFace,
) -> Result<Option<L::Slot>, Stop> {
    if cards.is_empty() {
        return Ok(None);
    }
    // See [CR 601.3](https://yawgatog.com/resources/magic-rules/#R6013): "A player can begin
    // to cast a spell only if a rule or effect allows that player to cast it". Which rule
    // changes are in force comes from the layer results, which the instructions before (an
    // exile with an object that a static ability reads, say) may have made stale, so they
    // are brought up to date before the options are found.
    layers::refresh(game.state, game.table, game.sink)?;
    let only = only_cost(game.table, resolution.ability);
    let mut options = match face {
        CastFace::Up => offer_options(game.state, game.table, cards, player, free, only)?,
        CastFace::DownTurnedUpWhenUsed => {
            face_down_offer_options(game.state, game.table, cards, player, free)?
        }
        CastFace::Transformed => {
            transformed_offer_options(game.state, game.table, cards, player, free)?
        }
        CastFace::Played => {
            let mut options = offer_options(game.state, game.table, cards, player, free, only)?;
            let lands =
                super::land::playable_during_resolution(game.state, game.table, cards, player);
            for &slot in game.state.in_game_order(game.table, lands)?.iter() {
                options.push(Opt::PlayLand(slot))?;
            }
            options
        }
    };
    if let Some(below) = below {
        // See CR 702.85a: "if the resulting spell’s mana value is less than this spell’s mana
        // value." Each option names the face that would be on the stack. See CR 107.3b: "the
        // only legal choice for X is 0" when casting without paying its mana cost.
        options.retain(|option| {
            if let Opt::Cast { slot, face, .. } = *option {
                game.state.card_def(game.table, slot).is_some_and(|def| {
                    i64::try_from(def.face(face).cost.total(0)).unwrap_or(i64::MAX) < below
                })
            } else {
                matches!(option, Opt::Pass)
            }
        });
    }
    if only == Some(OptionKind::Madness)
        && !crate::keywords::madness::whether(game, resolution, &mut options, player, cards)?
    {
        return Ok(None);
    }
    let question = Decision::options(
        player,
        DecisionKind::CastOffer,
        options,
        Prompt::new(Purpose::CastOffer),
    )
    .about(cards);
    let choice = resolution.answer_cast_step(game, &question)?;
    // "Play it" plays a land card (see CR 701.18b).
    if let Some(Opt::PlayLand(slot)) = question.candidates.option(choice) {
        super::land::play_during_resolution(game, resolution, player, slot)?;
        return Ok(Some(slot));
    }
    let Some(Opt::Cast {
        slot,
        face: cast_face,
        costs,
    }) = question.candidates.option(choice)
    else {
        return Ok(None);
    };
    // See CR 707.12: the copy "is created in the same zone the object is in and then cast".
    // The offer names the card, which the state the resolution replays from holds, and the copy
    // is made once it is chosen.
    let slot = if copy {
        game.state
            .make_card_copy(game.table, game.sink, slot, player)?
    } else {
        slot
    };
    let option = Opt::Cast {
        slot,
        face: cast_face,
        costs,
    };
    cast_during_resolution(game, resolution, player, option, free)?;
    if face == CastFace::DownTurnedUpWhenUsed {
        // The permanent the spell becomes is turned face up as it is used, after what cast it
        // has gone: the spell remembers it, and passes it on as it resolves.
        game.state.remember(slot, Memo::TurnsUpWhenUsed)?;
    }
    Ok(Some(slot))
}

/// The one alternative cost the resolving `ability` lets its card be cast for, if it is
/// miracle's or madness's triggered ability. Miracle's (see CR 702.94a): "you may cast it by
/// paying [cost] rather than its mana cost." Madness's (see CR 702.35a): "its owner may cast
/// it by paying [cost] rather than paying its mana cost."
#[inline]
fn only_cost(t: &GameTable, ability: &'static vellum_card::Ability) -> Option<OptionKind> {
    if t.can(Capability::Miracle) && ability.is_miracle() {
        Some(OptionKind::Miracle)
    } else if t.can(Capability::CastResolutionTriggers)
        && crate::keywords::madness::is_cast(ability)
    {
        Some(OptionKind::Madness)
    } else {
        None
    }
}

/// The options of a resolution's offer to cast a card (see CR 608.2g): not casting, then
/// each way of casting one of the cards.
fn offer_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cards: Bitboard<L::Slot>,
    player: Seat,
    free: bool,
    only: Option<OptionKind>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    out.push(Opt::Pass)?;
    // A spell with split second on the stack stops the cast (see CR 702.61a).
    if split_second::locks(s, t) {
        return Ok(out);
    }
    let now = Situation::of(player);
    let from = From::Resolution { free, only };
    cast_options::<L, true, false>(s, t, &now, cards, from, &mut out)?;
    now.complete()?;
    Ok(out)
}

/// The options of a resolution's offer to cast one of `cards` face down
/// ([`crate::card::CastFace::DownTurnedUpWhenUsed`]): not casting, then casting each card
/// face down.
fn face_down_offer_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cards: Bitboard<L::Slot>,
    player: Seat,
    free: bool,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    out.push(Opt::Pass)?;
    // A spell with split second on the stack stops the cast (see CR 702.61a).
    if split_second::locks(s, t) {
        return Ok(out);
    }
    let now = Situation::of(player);
    let from = From::Resolution { free, only: None };
    face_down_casts::<L, true>(s, t, &now, cards, from, &mut out)?;
    now.complete()?;
    Ok(out)
}

/// The options of a resolution's offer to cast one of `cards` transformed
/// ([`crate::card::CastFace::Transformed`]): not casting, then casting each card with its back
/// face up.
#[cold]
#[inline(never)]
fn transformed_offer_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cards: Bitboard<L::Slot>,
    player: Seat,
    free: bool,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    out.push(Opt::Pass)?;
    // A spell with split second on the stack stops the cast (see CR 702.61a).
    if split_second::locks(s, t) {
        return Ok(out);
    }
    let now = Situation::of(player);
    let from = From::Resolution { free, only: None };
    transformed_casts::<L, true>(s, t, &now, cards, from, &mut out)?;
    now.complete()?;
    Ok(out)
}

/// Appends the payable casts whose faces allow casting from the library while searching it
/// (see CR 608.2g). The search supplies the cards in the player's own library.
pub(crate) fn search_cast_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    library: Bitboard<L::Slot>,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    // A spell with split second on the stack stops the cast (see CR 702.61a).
    if split_second::locks(s, t) {
        return Ok(());
    }
    let now = Situation::of(player);
    let from = From::Resolution {
        free: false,
        only: None,
    };
    cast_options::<L, true, true>(s, t, &now, library, from, out)?;
    now.complete()
}

/// Performs a cast already chosen by the player during a resolution. At priority, the engine
/// commits the steps one at a time and the next step waits in [`Pending::Casting`]. Here that
/// same machine runs on the resolution's state, and every answer comes from its answer source.
/// A pause leaves the cast at its question in the replayed view. The committed state still
/// holds the original resolution and its record.
///
/// # Errors
///
/// Returns [`Stop::Pause`] for an unanswered choice and [`Stop::Full`] at a capacity limit.
///
/// # Panics
///
/// If `option` is not a legal cast.
pub fn cast_during_resolution<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    option: Opt<L>,
    free: bool,
) -> Result<(), Stop> {
    // The resolving entry still occupies its original place in the event stream. The
    // spell goes above it; all of its casting steps belong to that new entry.
    game.sink.enter(|entry| Cause::Player {
        player,
        entry: Some(StackIx::at(
            game.state.stack().len() + usize::from(entry.is_some()),
        )),
    });
    let cast = answer_steps(game, resolution, player, option, free);
    game.sink.leave();
    cast
}

fn answer_steps<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    player: Seat,
    option: Opt<L>,
    free: bool,
) -> Result<(), Stop> {
    steps::begin_cast(
        game.state,
        game.table,
        game.sink,
        player,
        option,
        Some(free),
    )?;
    while let Pending::Casting(casting) = *game.state.pending() {
        let question = steps::decision(game.state, game.table, game.sink, &casting)?;
        let choice = resolution.answer_cast_step(game, &question)?;
        steps::perform(
            game.state,
            game.table,
            game.sink,
            casting,
            question.candidates.option(choice),
            question.candidates.object(choice),
        )?;
    }
    Ok(())
}

/// Lets the player cast the card while it stays in its zone, or until this turn ends.
/// The spell costs `extra` more, and with `exile` it is exiled if it would go to a graveyard.
pub fn allow<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &Resolution<'_, L>,
    object: ObjectRef<L>,
    player: Seat,
    extra: u8,
    this_turn: bool,
    exile: bool,
) -> Result<(), Full> {
    let duration = if this_turn {
        Duration::EndOfTurn
    } else {
        Duration::Indefinite
    };
    let terms = CastTerms {
        costs_more: extra,
        exiled_instead: exile,
        ..CastTerms::PLAIN
    };
    grant(game, resolution, object, player, duration, terms)
}

/// Lets the player cast this incarnation of the card under the effect's terms
/// (see [CR 601.3]): "A player can begin to cast a spell only if a rule or effect allows
/// that player to cast it". Warp uses a window that opens on a later turn (see [CR 702.185a]):
/// "Its owner may cast this card after the current turn has ended for as long as it
/// remains exiled."
///
/// [CR 601.3]: https://yawgatog.com/resources/magic-rules/#R6013
/// [CR 702.185a]: https://yawgatog.com/resources/magic-rules/#R702185a
fn grant<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &Resolution<'_, L>,
    object: ObjectRef<L>,
    player: Seat,
    duration: Duration,
    terms: CastTerms,
) -> Result<(), Full> {
    let terms = Permission {
        player,
        increase: terms.costs_more,
        on_adventure: false,
        replacement: terms
            .exiled_instead
            .then_some(MoveReplacement::ExileInsteadOfGraveyard),
        unavailable_on_turn: terms.later_turns.then(|| game.state.turn().number()),
        free: terms.free,
        plays_land: terms.played,
        status: terms.status,
    };
    permit(game, resolution, object, terms, duration)
}

/// Starts a permission of what is resolving to cast the card `object`, if it is still that
/// object.
pub(crate) fn permit<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &Resolution<'_, L>,
    object: ObjectRef<L>,
    terms: Permission,
    duration: Duration,
) -> Result<(), Full> {
    if !game.state.is_current(object) {
        return Ok(());
    }
    let source = resolution.entry.card();
    (game.state).start_effect(source, Continuous::Cast(object, terms), duration)
}

/// The permission that lets `player` cast the card in `slot`, if one does.
pub(crate) fn permission<L: Layout>(
    s: &State<L>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
) -> Option<Permitted<L>> {
    let turn = s.turn().number();
    let found = s.cast_permissions().find(|p| {
        p.card.slot == slot
            && p.terms.player == player
            && p.terms.allows_face(face)
            && p.terms.available_on(turn)
    });
    match found {
        Some(p) if p.terms.status == PermitStatus::Plotted => {
            plotted_permission(s, player, slot, face)
        }
        found => found,
    }
}

/// [`permission`] where the first permission found is a plotted card's, which lets its
/// player cast it only at sorcery speed (see [CR 702.170d]): "A plotted card's owner may
/// cast it from exile without paying its mana cost during their main phase while the stack
/// is empty during any turn after the turn in which it became plotted." Out of line: only
/// a game with a plotted card comes here.
///
/// [CR 702.170d]: https://yawgatog.com/resources/magic-rules/#R702170d
#[cold]
#[inline(never)]
fn plotted_permission<L: Layout>(
    s: &State<L>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
) -> Option<Permitted<L>> {
    s.cast_permissions().find(|p| {
        p.card.slot == slot
            && p.terms.player == player
            && p.terms.allows_face(face)
            && p.terms.available(s.turn().number(), || {
                super::timing::sorcery_timing(s, player)
            })
    })
}

/// Whether the permission that lets `player` cast the card in `slot` is a foretold card's,
/// which allows only its foretell cost (see [CR 702.143a]).
///
/// [CR 702.143a]: https://yawgatog.com/resources/magic-rules/#R702143a
pub(crate) fn foretold<L: Layout>(s: &State<L>, player: Seat, slot: L::Slot, face: FaceIx) -> bool {
    permission(s, player, slot, face).is_some_and(|p| p.terms.status == PermitStatus::Foretold)
}

/// Starts, on `spell`, the terms of the permission it was cast under: its
/// cost increase
/// ([CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f): "plus all additional
/// costs and cost increases") and the replacement of where it goes as it leaves the stack
/// (see [CR 614.1a](https://yawgatog.com/resources/magic-rules/#R6141a)). The permission was
/// about the card where it was and ended as it left
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)); the spell is a new
/// object, and these end with it.
pub(crate) fn begin_on_spell<L: Layout>(
    s: &mut State<L>,
    spell: Spell<L>,
    permission: Permitted<L>,
) -> Result<(), Full> {
    let Permitted { terms, source, .. } = permission;
    if terms.increase > 0 {
        let cost = Continuous::Cost(spell, CostChange::Increase(terms.increase));
        s.start_effect(source, cost, Duration::Indefinite)?;
    }
    if let Some(replacement) = terms.replacement {
        let goes = Continuous::Move(spell.into(), replacement);
        s.start_effect(source, goes, Duration::Indefinite)?;
    }
    Ok(())
}

/// [`Effect::MayCast`](vellum_card::Effect::MayCast) offers one cast. Its outcome is the
/// spell the player cast, if any: with `copy`, the copy of the card chosen.
#[allow(clippy::too_many_arguments)]
pub(crate) fn may_cast_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    card: Objects,
    free: bool,
    free_below: Option<Amount>,
    copy: bool,
    face: CastFace,
    within_x: bool,
) -> Result<Outcome<L>, Stop> {
    let mut cards = run.scene().objects(card);
    let below = free_below
        .map(|amount| run.scene().value(amount))
        .transpose()?;
    let Some(player) = run.one(player) else {
        return Ok(Outcome::NOTHING);
    };
    let (game, resolution) = run.resolving();
    if within_x {
        cards = within_spent(game.state, game.table, cards, resolution.entry.spent_on_x());
    }
    Ok(
        offer_spell(game, resolution, cards, player, free, below, copy, face)?
            .map_or(Outcome::NOTHING, |slot| {
                Outcome::acted_on(run.state(), Bitboard::single(slot))
            }),
    )
}

/// [`Effect::PermitCast`](vellum_card::Effect::PermitCast): "[Player] may cast [cards]
/// [duration]" (see CR 601.3), on the stated terms. A permission addressed to the owners
/// of the affected cards grants each one permission for the cards they own. The outcome
/// is the cards.
pub(crate) fn permit_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Players,
    cards: Objects,
    duration: vellum_card::Duration,
    terms: CastTerms,
) -> Result<Outcome<L>, Full> {
    let their_owners = player == Players::OwnerOf(cards);
    let player = if their_owners {
        None
    } else {
        let Some(player) = run.one(player) else {
            return Ok(Outcome::NOTHING);
        };
        Some(player)
    };
    let cards = run.scene().objects(cards);
    let duration = match duration {
        vellum_card::Duration::EndOfTurn => Duration::EndOfTurn,
        vellum_card::Duration::Indefinite => Duration::Indefinite,
        vellum_card::Duration::UntilYourNextTurn
        | vellum_card::Duration::WhileControlled
        | vellum_card::Duration::WhileAttached => no_primitive(&duration),
    };
    for &slot in run.in_game_order(cards)?.iter() {
        if run.state().card_behind(slot).is_none() {
            continue;
        }
        let player = player
            .or_else(|| run.state().object(slot).owner())
            .unwrap_or_else(|| run.taker());
        // See CR 701.18b: "To play a card means to play that card as a land or to cast that card
        // as a spell, whichever is appropriate." The permission records whether it plays a land.
        let card = run.state().object_ref(slot);
        let (game, resolution) = run.resolving();
        grant(game, resolution, card, player, duration, terms)?;
    }
    Ok(Outcome::acted_on(run.state(), cards))
}

/// The cards of `cards` "whose mana cost could be paid by some amount of, or all of, the mana
/// you spent on {X}" ([`super::spent_pays`]), the mana `spent`. Out of line: only an
/// offer limited by it comes here.
#[cold]
#[inline(never)]
fn within_spent<L: Layout>(
    s: &State<L>,
    t: &crate::table::GameTable,
    cards: Bitboard<L::Slot>,
    spent: crate::state::ManaAmounts,
) -> Bitboard<L::Slot> {
    let spent = spent.map(u32::from);
    cards.filter(|slot| {
        // A split card's mana cost is both halves' combined (see CR 709.4b).
        s.card_def(t, slot).is_some() && super::spent_pays(s.copiable(slot).mana_cost(t), spent)
    })
}
