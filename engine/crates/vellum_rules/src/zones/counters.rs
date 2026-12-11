//! Counters (see [CR 122](https://yawgatog.com/resources/magic-rules/#R122)).
//!
//! Implements: CR 122.1d, CR 122.6, CR 701.10e

use vellum_kernel::Number as _;

use vellum_card::{Amount, Objects, Players};

use crate::bitboard::Bitboard;
use vellum_kernel::reference::{Permanent, Permanents};

use crate::fixed::Full;
use crate::game::Game;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::replacement;
use crate::replacement::event::{self, Event, Sink};
use crate::state::{CounterKind, ObjectRef, State, Zone};
use crate::table::GameTable;

mod together;
pub(crate) use together::{Together, listened};

/// Puts `amount` counters of a kind on a permanent
/// ([CR 122.6](https://yawgatog.com/resources/magic-rules/#R1226)), as many as the
/// replacement effects of counters leave ([`replacement::counters`]). `by_effect` says whether
/// an effect puts them, rather than a cost or a rule, which some of those replacements ask.
/// One that has changed zones since gets none (see CR 400.7).
#[inline]
pub fn add<L: Layout>(
    game: &mut Game<'_, L>,
    object: Permanent<L>,
    kind: CounterKind,
    amount: L::Count,
    by_effect: bool,
) -> Result<(), Full> {
    add_with_cause(game, object, kind, amount, by_effect, false)
}

/// Puts counters on a permanent as part of an amass action.
#[cold]
#[inline(never)]
pub(crate) fn add_amass<L: Layout>(
    game: &mut Game<'_, L>,
    object: Permanent<L>,
    kind: CounterKind,
    amount: L::Count,
    by_effect: bool,
) -> Result<(), Full> {
    add_with_cause(game, object, kind, amount, by_effect, true)
}

#[inline]
fn add_with_cause<L: Layout>(
    game: &mut Game<'_, L>,
    object: Permanent<L>,
    kind: CounterKind,
    amount: L::Count,
    by_effect: bool,
    amass: bool,
) -> Result<(), Full> {
    let Some(object) = game.state.current(ObjectRef::from(object)) else {
        return Ok(());
    };
    let slot = object.reference().slot;
    if amount.is_zero() || !game.state.object(slot).on_battlefield() {
        return Ok(());
    }
    let amount = replacement::counters(
        game.state,
        game.table,
        game.sink,
        replacement::Counters {
            on: slot,
            kind,
            amount,
            by_effect,
        },
    )?;
    if kind == CounterKind::Lore {
        return add_lore(game, object, amount);
    }
    let layered = game.state.layers_read_counters(game.table, slot, kind);
    let e = if amass {
        game.state
            .add_amass_counters(object, kind, amount, layered)?
    } else {
        game.state.add_counters(object, kind, amount, layered)?
    };
    game.settle(e)
}

/// Puts the counters of [`add_with_cause`] on the permanent by an effect, and returns the event
/// of it for the caller to settle ([`Together`]). Lore counters, which also match chapter
/// abilities, are settled here. Out of line: only a game with an ability that listens for
/// counters put comes here.
#[cold]
#[inline(never)]
fn place<L: Layout>(
    game: &mut Game<'_, L>,
    object: Permanent<L>,
    kind: CounterKind,
    amount: L::Count,
    by_effect: bool,
    amass: bool,
) -> Result<Option<Event<L>>, Full> {
    let Some(object) = game.state.current(ObjectRef::from(object)) else {
        return Ok(None);
    };
    let slot = object.reference().slot;
    if amount.is_zero() || !game.state.object(slot).on_battlefield() {
        return Ok(None);
    }
    let amount = replacement::counters(
        game.state,
        game.table,
        game.sink,
        replacement::Counters {
            on: slot,
            kind,
            amount,
            by_effect,
        },
    )?;
    if kind == CounterKind::Lore {
        add_lore(game, object, amount)?;
        return Ok(None);
    }
    let layered = game.state.layers_read_counters(game.table, slot, kind);
    Ok(Some(if amass {
        game.state
            .add_amass_counters(object, kind, amount, layered)?
    } else {
        game.state.add_counters(object, kind, amount, layered)?
    }))
}

/// Lore placement also matches any chapter thresholds it crosses (see CR 715.2b).
#[cold]
#[inline(never)]
fn add_lore<L: Layout>(
    game: &mut Game<'_, L>,
    object: vellum_kernel::reference::Current<ObjectRef<L>>,
    amount: L::Count,
) -> Result<(), Full> {
    let slot = object.reference().slot;
    let kind = CounterKind::Lore;
    let before = game.state.counters_of(slot, kind);
    let layered = game.state.layers_read_counters(game.table, slot, kind);
    let e = game.state.add_counters(object, kind, amount, layered)?;
    game.settle(e)?;
    if game.table.can(crate::table::Capability::Saga) {
        crate::saga::match_lore(game.state, game.table, slot, before)?;
    }
    Ok(())
}

/// The replacement effect of stun counters ([CR 122.1d]): "One or more stun counters on a
/// permanent create a single replacement effect that stops the permanent from untapping. That
/// effect is “If a permanent with a stun counter on it would become untapped, instead remove a
/// stun counter from it.”" Called for a tapped `permanent` that would untap, whether in its
/// controller's untap step or by an effect. Returns whether it had a stun counter, in which
/// case one counter came off and the permanent stays tapped.
///
/// [CR 122.1d]: https://yawgatog.com/resources/magic-rules/#R1221d
#[cold]
#[inline(never)]
pub(crate) fn stun_instead_of_untap<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    permanent: Permanent<L>,
) -> Result<bool, Full> {
    let slot = permanent.slot();
    if s.counters_of(slot, CounterKind::Stun).is_zero() {
        return Ok(false);
    }
    let Some(object) = s.current(ObjectRef::from(permanent)) else {
        return Ok(false);
    };
    let layered = s.layers_read_counters(t, slot, CounterKind::Stun);
    let e = s.remove_counters(object, CounterKind::Stun, L::Count::ONE, layered);
    event::settle(s, t, sink, e)?;
    Ok(true)
}

/// Removes up to `amount` counters of a kind from a permanent: as many as it has
/// (see [CR 609.3](https://yawgatog.com/resources/magic-rules/#R6093)).
#[inline]
pub fn remove<L: Layout>(
    game: &mut Game<'_, L>,
    object: Permanent<L>,
    kind: CounterKind,
    amount: L::Count,
) -> Result<(), Full> {
    let Some(object) = game.state.permanent(object.into()) else {
        return Ok(());
    };
    remove_from_object(game, object.into(), kind, amount)
}

/// Removes counters from an object whose own ability can use them outside the battlefield
/// (see [CR 113.6]). The caller's cost determines the source's zone.
///
/// [CR 113.6]: https://yawgatog.com/resources/magic-rules/#R1136
#[inline]
pub(crate) fn remove_from_object<L: Layout>(
    game: &mut Game<'_, L>,
    object: ObjectRef<L>,
    kind: CounterKind,
    amount: L::Count,
) -> Result<(), Full> {
    let Some(object) = game.state.current(object) else {
        return Ok(());
    };
    let slot = object.reference().slot;
    let amount = amount.min(game.state.counters_of(slot, kind));
    if amount.is_zero() {
        return Ok(());
    }
    let layered = game.state.layers_read_counters(game.table, slot, kind);
    let e = game.state.remove_counters(object, kind, amount, layered);
    game.settle(e)
}

/// [`Effect::AddCounters`](vellum_card::Effect::AddCounters): "Put [count] [kind] counters on
/// [objects]" (see CR 122.1). The outcome is the counters put.
pub(crate) fn add_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    // An effect puts these counters.
    let outcome = if together::listened(run.game().table) {
        together::add_instruction(run, objects, kind, count)?
    } else {
        change(run, objects, kind, count, |game, object, kind, n| {
            add(game, object, kind, n, true)
        })?
    };
    if !outcome.objects.is_empty() {
        return Ok(outcome);
    }
    in_exile(run, objects, kind, count, true)
}

/// [`Effect::DoubleCounters`](vellum_card::Effect::DoubleCounters): "Double the number of
/// [kind] counters on [objects]" ([CR 701.10e]): "To double the number of a kind of counters on
/// a player or permanent, give that player or permanent as many of those counters as that
/// player or permanent already has." Each permanent is given its counters by an effect, so the
/// replacement effects of counters apply to each placement. The outcome is the counters put.
///
/// [`Full`] when the number given does not fit beside the number it has.
///
/// [CR 701.10e]: https://yawgatog.com/resources/magic-rules/#R70110e
pub(crate) fn double<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
) -> Result<Outcome<L>, Full> {
    if together::listened(run.game().table) {
        return together::double(run, objects, kind);
    }
    double_with(run, objects, kind, |game, object, kind, n| {
        add(game, object, kind, n, true)
    })
}

/// [`double`], giving each permanent its counters with `add`.
fn double_with<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    mut add: impl FnMut(&mut Game<'_, L>, Permanent<L>, CounterKind, L::Count) -> Result<(), Full>,
) -> Result<Outcome<L>, Full> {
    let permanents = run.permanents(objects);
    let before = counters_on(run, permanents, Some(kind));
    let mut left = permanents;
    while let Some(object) = run.state().next_permanent(&mut left) {
        let has = run.state().counters_of(object.slot(), kind);
        add(run.game(), object, kind, has)?;
    }
    let after = counters_on(run, permanents, Some(kind));
    Ok(Outcome::of_count(
        permanents.slots(),
        L::Count::try_from_u64(after.abs_diff(before)).ok_or(Full::here())?,
    ))
}

/// [`Effect::RemoveCounters`](vellum_card::Effect::RemoveCounters): "Remove [count] [kind]
/// counters from [objects]", as many as each has (see CR 609.3). The outcome is the counters
/// removed.
pub(crate) fn remove_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let outcome = change(run, objects, kind, count, remove)?;
    if !outcome.objects.is_empty() {
        return Ok(outcome);
    }
    in_exile(run, objects, kind, count, false)
}

/// Puts counters on each card in exile `objects` names, or with `add` false removes them, as
/// suspend's special action and upkeep trigger do with time counters (see [CR 702.62a]):
/// "exile it with N time counters on it" and "remove a time counter from it". Read only when
/// the instruction found no permanent to act on. No replacement effect of counters applies: each
/// one modifies counters put on a permanent or a player. The outcome is the counters put or
/// removed.
///
/// [CR 702.62a]: https://yawgatog.com/resources/magic-rules/#R70262a
#[cold]
#[inline(never)]
fn in_exile<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    count: Amount,
    add: bool,
) -> Result<Outcome<L>, Full> {
    let cards = run.scene().objects(objects) & run.state().in_zone(Zone::Exile);
    if cards.is_empty() {
        return Ok(Outcome::NOTHING);
    }
    let count = run.scene().amount(count)?;
    let total = |s: &State<L>| cards.sum(|slot| s.counters_of(slot, kind).to_i64().unsigned_abs());
    let before = total(run.state());
    for &slot in run.in_game_order(cards)?.iter() {
        let object = run.state().object_ref(slot);
        let game = run.game();
        if add {
            let Some(current) = game.state.current(object) else {
                continue;
            };
            let e = game.state.add_counters(current, kind, count, false)?;
            game.settle(e)?;
        } else {
            remove_from_object(game, object, kind, count)?;
        }
    }
    let after = total(run.state());
    Ok(Outcome::of_count(
        cards,
        L::Count::try_from_u64(after.abs_diff(before)).ok_or(Full::here())?,
    ))
}

/// [`Effect::RemoveAllCounters`](vellum_card::Effect::RemoveAllCounters): "Remove all
/// counters from [objects]", every kind each has (see CR 122.1). The outcome is the counters
/// removed.
pub(crate) fn remove_all_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let permanents = run.permanents(objects);
    let before = counters_on(run, permanents, None);
    let mut left = permanents;
    while let Some(object) = run.state().next_permanent(&mut left) {
        // Each kind it has; `remove` takes as many as there are.
        for &kind in CounterKind::ALL {
            remove(run.game(), object, kind, L::Count::MAX)?;
        }
    }
    let after = counters_on(run, permanents, None);
    Ok(Outcome::of_count(
        permanents.slots(),
        L::Count::try_from_u64(after.abs_diff(before)).ok_or(Full::here())?,
    ))
}

/// Puts counters on each permanent `objects` names, or removes them, with `change`, in the
/// order the permanents entered the battlefield.
fn change<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
    kind: CounterKind,
    count: Amount,
    mut change: impl FnMut(&mut Game<'_, L>, Permanent<L>, CounterKind, L::Count) -> Result<(), Full>,
) -> Result<Outcome<L>, Full> {
    let count = run.scene().amount(count)?;
    let permanents = run.permanents(objects);
    let before = counters_on(run, permanents, Some(kind));
    let mut left = permanents;
    while let Some(object) = run.state().next_permanent(&mut left) {
        change(run.game(), object, kind, count)?;
    }
    let after = counters_on(run, permanents, Some(kind));
    Ok(Outcome::of_count(
        permanents.slots(),
        L::Count::try_from_u64(after.abs_diff(before)).ok_or(Full::here())?,
    ))
}

/// The counters of `kind` on `permanents`, or of every kind with none.
fn counters_on<L: Layout>(
    run: &Run<'_, '_, L>,
    permanents: Permanents<L>,
    kind: Option<CounterKind>,
) -> u64 {
    let s = run.state();
    permanents.slots().sum(|slot| match kind {
        Some(kind) => s.counters_of(slot, kind).to_i64().unsigned_abs(),
        None => s
            .counters(slot)
            .iter()
            .map(|(_, n)| n.to_i64().unsigned_abs())
            .sum(),
    })
}

/// Gives each player named by the instruction counters of this kind (see CR 122.1).
#[cold]
#[inline(never)]
pub(crate) fn add_player_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    who: Players,
    kind: CounterKind,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let scene = run.scene();
    let count = scene.amount(count)?;
    let players = scene.players(who);
    let (game, _) = run.resolving();
    let mut outcome = Outcome::NOTHING;
    for player in players.in_seat_order() {
        give_player_counters(game, player, kind, count)?;
        outcome = outcome.with(Outcome::of_count(Bitboard::EMPTY, count))?;
    }
    Ok(outcome)
}

/// Gives `player` `count` counters of `kind` (see CR 122.1), as an effect's instruction
/// "[player] gets [count] [kind] counters" does, or poison counters for toxic's damage.
pub(crate) fn give_player_counters<L: Layout>(
    game: &mut Game<'_, L>,
    player: crate::ids::Seat,
    kind: CounterKind,
    count: L::Count,
) -> Result<(), Full> {
    debug_assert!(game.table.can(crate::table::Capability::PlayerCounters));
    game.state.add_player_counters(player, kind, count)?;
    if !count.is_zero() {
        let count = game.state.player_counters_of(player, kind);
        game.sink.note(replacement::event::Event::PlayerCounters {
            player,
            kind,
            count,
        });
    }
    Ok(())
}
