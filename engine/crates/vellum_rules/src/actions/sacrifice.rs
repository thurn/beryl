//! Sacrifice ([CR 701.21](https://yawgatog.com/resources/magic-rules/#R70121)).
//!
//! Implements: CR 701.21

use vellum_card::{Amount, DistinctTypes, Filter, Objects, Players, Prompt, Purpose, Seat, Types};
use vellum_kernel::reference::{Permanent, Permanents};

use crate::bitboard::Bitboard;
use crate::card::Stop;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::game::Game;
use crate::interpret::{Outcome, Run, choices};
use crate::layout::Layout;
use crate::replacement::event::Reason;
use crate::state::Zone;
use crate::zones;

/// Sacrifices a permanent ([CR 701.21a](https://yawgatog.com/resources/magic-rules/#R70121a)):
/// "To sacrifice a permanent, its controller moves it from the battlefield directly to its
/// owner's graveyard." One that has left the battlefield since is not sacrificed (see CR 400.7).
#[inline]
pub fn sacrifice<L: Layout>(game: &mut Game<'_, L>, permanent: Permanent<L>) -> Result<(), Full> {
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(());
    };
    zones::move_to(game, permanent.into(), Zone::Graveyard, Reason::Sacrifice)
}

/// Sacrifices a set of permanents simultaneously (CR 701.21a): one event, so "whenever one
/// or more" abilities see them together.
#[inline]
pub fn sacrifice_all<L: Layout>(
    game: &mut Game<'_, L>,
    permanents: Permanents<L>,
) -> Result<(), Full> {
    let permanents = permanents.slots();
    zones::move_all(game, permanents, Zone::Graveyard, Reason::Sacrifice)
}

/// [`Effect::Sacrifice`](vellum_card::Effect::Sacrifice): "Sacrifice [objects]" (CR 701.21a).
/// The outcome is the permanents that left the battlefield.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let permanents = run.permanents(objects);
    if permanents.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(permanents.slots())?;
    let found = run.with_piles(permanents.slots());
    sacrifice_all(run.game(), permanents)?;
    Ok(run.left_the_battlefield(found))
}

/// "You may sacrifice a [permanent]": `player` may choose one permanent they control that
/// `filter` accepts, and sacrifices it (CR 701.21a). The yes or no and the pick name the same
/// permanents, so the client asks both on one screen, as Arena's "Sacrifice a creature?" over
/// Decline and Submit 0 does. With none to choose there is nothing to ask (see
/// [CR 608.2d](https://yawgatog.com/resources/magic-rules/#R6082d)): "The player can't choose
/// an option that's illegal or impossible". The outcome is the permanent that left the
/// battlefield, or nothing when the player declined.
///
/// Out of line: a game without a card that says this never comes here.
#[cold]
#[inline(never)]
pub(crate) fn optional_one<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: Seat,
    filter: Filter,
    other: bool,
) -> Result<Outcome<L>, Stop> {
    let candidates = candidates(run, player, filter, other);
    let (game, resolution) = run.resolving();
    let prompt = Prompt::new(Purpose::Sacrifice).most(1);
    // The question names what may be sacrificed: "Sacrifice a creature?".
    let picked = resolution.described_by(filter, |resolution| {
        choices::may_pick(game, resolution, player, candidates, prompt)
    })?;
    let Some(slot) = picked else {
        return Ok(Outcome::NOTHING);
    };
    let permanents = run.state().permanents_in([slot].into_iter().collect());
    if permanents.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(permanents.slots())?;
    let found = run.with_piles(permanents.slots());
    sacrifice_all(run.game(), permanents)?;
    Ok(run.left_the_battlefield(found))
}

/// Permanents the named player can choose to sacrifice (CR 701.21a). With `other`, "another":
/// never the ability's source.
pub(crate) fn candidates<L: Layout>(
    run: &Run<'_, '_, L>,
    player: Seat,
    filter: Filter,
    other: bool,
) -> Bitboard<L::Slot> {
    let state = run.state();
    let theirs = state
        .in_zone(Zone::Battlefield)
        .filter(|slot| state.controller(slot) == player);
    let accepted = run.scene().passing(theirs, filter);
    if !other {
        return accepted;
    }
    // "Another creature or an artifact": "another" modifies the first alternative only, so the
    // source stays a candidate where it is accepted by a later one, as an artifact that is
    // also a creature is.
    let source = run.scene().objects(Objects::This);
    let kept = match filter {
        Filter::AnyOf([_, rest @ ..]) if !rest.is_empty() => {
            run.scene().passing(source, Filter::AnyOf(rest))
        }
        _ => Bitboard::EMPTY,
    };
    (accepted & !source) | kept
}

/// [`Effect::SacrificeChosen`](vellum_card::Effect::SacrificeChosen): "[Players] sacrifices
/// [count] [permanents] of their choice", as annihilator's "defending player sacrifices N
/// permanents" (see [CR 702.86a](https://yawgatog.com/resources/magic-rules/#R70286a)). Each
/// player, in turn order, chooses that many permanents they control that the filter accepts, in
/// one prompt whose count falls with each pick; one who controls no more than that many is not
/// asked, and sacrifices all of them. A player can sacrifice only a permanent they control
/// (CR 701.21a): "A player can't sacrifice something that isn't a permanent, or something
/// that's a permanent they don't control." Then every chosen permanent is sacrificed at once
/// (see [CR 101.4](https://yawgatog.com/resources/magic-rules/#R1014)): "the active player ...
/// makes any choices required, then the next player in turn order ... Then the actions happen
/// simultaneously." The outcome is the permanents that left the battlefield.
///
/// Out of line: a game without a card that says this never comes here.
#[cold]
#[inline(never)]
pub(crate) fn chosen_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    filter: Filter,
    count: Amount,
    distinct_types: Types,
    other: bool,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().count_amount(count)?;
    if count == 0 {
        return Ok(Outcome::NOTHING);
    }
    let mut chosen = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let candidates = candidates(run, player, filter, other);
        if !distinct_types.is_empty() {
            chosen |= choose_by_type(run, player, candidates, distinct_types, count)?;
            continue;
        }
        if run.state().count_objects(candidates) <= u64::from(count) {
            chosen |= candidates;
            continue;
        }
        let (game, resolution) = run.resolving();
        let mut theirs = Bitboard::EMPTY;
        while theirs.count() < count {
            let left = u16::try_from(count - theirs.count()).unwrap_or(u16::MAX);
            let prompt = Prompt::new(Purpose::Sacrifice).most(left);
            let slot = choices::pick(game, resolution, player, candidates & !theirs, prompt)?;
            theirs.insert(slot);
        }
        chosen |= theirs;
    }
    let permanents = run.state().permanents_in(chosen);
    if permanents.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(permanents.slots())?;
    let found = run.with_piles(permanents.slots());
    sacrifice_all(run.game(), permanents)?;
    Ok(run.left_the_battlefield(found))
}

/// Selects the largest payable number of distinct types before moving any permanents.
/// A permanent may satisfy any one of its types (see [CR 205.2b]): "Some objects have more
/// than one card type (for example, an artifact creature)."
///
/// [CR 205.2b]: https://yawgatog.com/resources/magic-rules/#R2052b
#[cold]
#[inline(never)]
fn choose_by_type<L: Layout>(
    run: &mut Run<'_, '_, L>,
    player: crate::ids::Seat,
    mut candidates: Bitboard<L::Slot>,
    types: Types,
    count: u32,
) -> Result<Bitboard<L::Slot>, Stop> {
    let (game, resolution) = run.resolving();
    let eligible = |game: &Game<'_, L>, slot| Types(game.state.types(game.table, slot).0 & types.0);
    candidates = candidates.filter(|slot| !eligible(game, slot).is_empty());
    let (_, most) = candidates.fold(
        (DistinctTypes::default(), 0),
        |(mut matching, mut total), slot| {
            let card_types = eligible(game, slot);
            let copies = game.state.multiplicity(slot).min(u64::from(count));
            for _ in 0..copies {
                if total >= count || !matching.try_add(card_types) {
                    break;
                }
                total += 1;
            }
            (matching, total)
        },
    );
    if game.state.count_objects(candidates) == u64::from(most) {
        return Ok(candidates);
    }
    let mut matching = DistinctTypes::default();
    let mut chosen = Bitboard::EMPTY;
    for left in (1..=most).rev() {
        let offered = candidates.filter(|slot| matching.accepts(eligible(game, slot)));
        let prompt = Prompt::new(Purpose::Sacrifice).most(u16::try_from(left).unwrap_or(u16::MAX));
        let slot = choices::pick(game, resolution, player, offered, prompt)?;
        let added = matching.try_add(eligible(game, slot));
        debug_assert!(
            added,
            "an offered permanent satisfies one of the remaining types"
        );
        let picked = crate::zones::tokens::stack::split_one(game.state, slot)?;
        if picked == slot {
            candidates.remove(slot);
        }
        chosen.insert(picked);
    }
    Ok(chosen)
}

/// Each player chooses in turn order, then sacrifices everything else in their pool
/// simultaneously (see [CR 101.4]): "the active player ... makes any choices required,
/// then the next player in turn order ... Then the actions happen simultaneously."
/// One permanent can qualify for several categories (see [CR 205.2b]): "Such objects satisfy
/// the criteria for any effect that applies to any of their card types."
/// As for any sacrifice (CR 701.21a), "A player can't sacrifice something that isn't a
/// permanent, or something that's a permanent they don't control."
///
/// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
/// [CR 205.2b]: https://yawgatog.com/resources/magic-rules/#R2052b
#[cold]
#[inline(never)]
pub(crate) fn keep_by_type_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    among: Filter,
    types: &[Types],
) -> Result<Outcome<L>, Stop> {
    let game = run.game();
    layers::refresh(game.state, game.table, game.sink)?;
    let mut to_sacrifice = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let ours = run
            .state()
            .in_zone(Zone::Battlefield)
            .filter(|slot| run.state().controller(slot) == player);
        let mut pool = run.scene().passing(ours, among);
        let (game, resolution) = run.resolving();
        let mut keep = Bitboard::EMPTY;
        for &category in types {
            let candidates =
                pool.filter(|slot| game.state.types(game.table, slot).intersects(category));
            if !candidates.is_empty() {
                let prompt = Prompt::new(Purpose::KeepByType).count(category.0).most(1);
                let offered = crate::engine::collapse(game.state, candidates & keep)
                    | crate::engine::collapse(game.state, candidates & !keep);
                let kept = choices::pick_prepared(
                    game,
                    resolution,
                    player,
                    offered,
                    prompt,
                    Bitboard::EMPTY,
                )?;
                // Picking one token out of a stack can allocate a slot for it.
                pool.insert(kept);
                keep.insert(kept);
            }
        }
        to_sacrifice |= pool & !keep;
    }
    let permanents = run.state().permanents_in(to_sacrifice);
    if permanents.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    run.remember(to_sacrifice)?;
    let found = run.with_piles(to_sacrifice);
    sacrifice_all(run.game(), permanents)?;
    Ok(run.left_the_battlefield(found))
}
