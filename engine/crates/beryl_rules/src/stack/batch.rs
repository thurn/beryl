//! Batched resolution for stacked triggers in `State<Large>`: per-member self-mutating
//! resolution, O(1) closed-form linear batching, and per-copy peel fallback.
//!
//! Implements: none. Resolves batched stack entries under the rules declared by its parent module.

use beryl_card::{
    Ability, AbilityKind, Amount, Behavior, Comparison, Condition, CounterKind, Effect, Keywords,
    Objects, Recipients, TriggerEvent, Types, Zone as CardZone,
};
use beryl_kernel::format::SimultaneousDraws;
use beryl_kernel::stacks::{MAX_MULTIPLICITY, TriggerBatch as _};
use beryl_kernel::{Number as _, UnsignedNumber as _};

use crate::actions::mill;
use crate::additions::Addition;
use crate::combat::damage;
use crate::continuous::rule_change;
use crate::filter::Filter;
use crate::fixed::Full;
use crate::game::{Game, life};
use crate::interpret::{self, Run, Scene};
use crate::layout::{Layout, Queue};
use crate::query::Copiable;
use crate::replacement::event::{Event, EventKind, Recipient, ReplacementKind, Sink};
use crate::resolution::Resolution;
use crate::stack::resolve::{condition_fails, legal_targets};
use crate::state::{StackEntry, StackItem, State, TargetPlaces};
use crate::table::GameTable;
use crate::zones::tokens::{self, TokenEntry};
use crate::zones::{counters, drawing};

/// Result of attempting O(1) batched resolution on the top [`StackEntry`].
pub(super) enum BatchOutcome {
    /// The batch resolved in O(1) (either completely or up to an SBA short-circuit).
    Resolved,
    /// The effect is not batchable; the caller should peel one copy and resolve normally.
    PeelOne,
}

/// Attempts to resolve a batched top-of-stack triggered ability (`count > 1` or `per_member`)
/// in O(1):
/// - `per_member` self-mutating triggers (such as Prowess on stacked Monk tokens) apply once
///   to the intact token stack, or split `count` tokens off it when peeled/interrupted.
/// - Linear effects (`GainLife`, `LoseLife`, `DealDamage`, non-Lore `AddCounters`,
///   `CreateTokens`, `CreateCopies(Objects::This)`, `Mill`, `Draw`, and invariant `If`) resolve
///   in closed form with SBA short-circuiting on player loss or lethal creature damage.
/// - Everything else returns [`BatchOutcome::PeelOne`] for per-copy resolution.
#[cold]
#[inline(never)]
pub(super) fn try_resolve<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    ability: Option<&'static Ability>,
) -> Result<BatchOutcome, Full> {
    let Some(ability) = ability else {
        return Ok(BatchOutcome::PeelOne);
    };
    let entry = s.stack().last().expect("a batched stack entry").clone();
    if entry.spell().is_some()
        || ability.kind() != AbilityKind::Triggered
        || ability.modes().is_some()
    {
        return Ok(BatchOutcome::PeelOne);
    }
    let legal = legal_targets(s, t, &entry, ability);
    // see CR 608.2b: if all targets are illegal, the whole batch fails to resolve.
    if !entry.targets.is_empty() && legal.is_empty() {
        let _ = s.pop_resolving_entry(t);
        sink.enter_resolution(|| s.stack().len());
        finish_batch(s, sink, true);
        return Ok(BatchOutcome::Resolved);
    }
    // see CR 603.4: if the intervening "if" condition no longer holds, the whole batch does nothing.
    if condition_fails(s, t, &entry, ability) {
        let _ = s.pop_resolving_entry(t);
        sink.enter_resolution(|| s.stack().len());
        finish_batch(s, sink, true);
        return Ok(BatchOutcome::Resolved);
    }
    let Behavior::Data(effect) = ability.body() else {
        return Ok(BatchOutcome::PeelOne);
    };

    // 1. Per-member self-mutating triggers (e.g., Prowess on stacked Monk tokens).
    if entry.batch.per_member() && mutates_self(effect) {
        return resolve_per_member_self(s, t, sink, entry, ability, legal);
    }

    let count = entry.batch.count();
    if count <= 1 {
        return Ok(BatchOutcome::PeelOne);
    }

    // 2. O(1) closed-form linear batching.
    resolve_linear(s, t, sink, &entry, ability, &legal, effect, count)
}

/// Resolves a `per_member` self-mutating trigger (such as Prowess):
/// - If `count == multiplicity(source)`, applies the mutation once to the whole stack.
/// - If `count < multiplicity(source)` (e.g., 1 copy was peeled or Stifled), splits `count`
///   tokens off the stack via [`State::split_token_stack`] and applies once to the split stack.
/// - If `count > multiplicity(source)`, applies once to the surviving stack (and keeps the
///   remainder only if the trigger event itself can have multiplicity > 1).
fn resolve_per_member_self<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut entry: StackEntry<L>,
    ability: &'static Ability,
    legal: TargetPlaces<L>,
) -> Result<BatchOutcome, Full> {
    let count = entry.batch.count();
    let mut keep_remaining: Option<u64> = None;

    if let Some(source) = entry.source()
        && s.permanent(source).is_some()
    {
        let mult = s.multiplicity(source.slot);
        if count < mult {
            let split_slot = s.split_token_stack(source.slot, count)?;
            let split_ref = s.object_ref(split_slot);
            if let StackItem::Triggered { ref mut of, .. } = entry.item {
                of.source = Some(split_ref);
            }
        } else if count > mult
            && !ability.trigger().is_some_and(|tr| {
                matches!(
                    tr.event,
                    TriggerEvent::Casts
                        | TriggerEvent::CastsFrom(_)
                        | TriggerEvent::Step(_)
                        | TriggerEvent::Attacks
                        | TriggerEvent::TurnedFaceUp
                        | TriggerEvent::ClassLevel(_)
                )
            })
        {
            keep_remaining = Some(count - mult);
        }
    }

    let popped = if let Some(rem) = keep_remaining {
        s.set_top_batch_count(rem);
        sink.enter_resolution(|| s.stack().len() - 1);
        false
    } else {
        let _ = s.pop_resolving_entry(t);
        sink.enter_resolution(|| s.stack().len());
        true
    };

    let mut resolution = Resolution::new(entry, ability, legal, None);
    let mut game = Game::new(s, t, sink);
    crate::coverage::hit(ability);
    let flow = interpret::resolve(&mut game, &mut resolution);
    let paused = interpret::finish(&mut game, flow)?;
    debug_assert!(!paused, "a non-asking per-member trigger paused");
    if game.state.outcome().is_some() {
        return Ok(BatchOutcome::Resolved);
    }
    finish_batch(game.state, game.sink, popped);
    Ok(BatchOutcome::Resolved)
}

/// Runs a read-only evaluation closure against a temporary [`Run`] scoped to `s` and `sink`,
/// releasing the mutable borrows of `s` and `sink` as soon as the closure returns.
fn with_run<L: Layout, R>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    ability: &'static Ability,
    legal: &TargetPlaces<L>,
    f: impl FnOnce(&Run<'_, '_, L>) -> R,
) -> R {
    let mut game = Game::new(s, t, sink);
    let mut resolution = Resolution::new(entry.clone(), ability, legal.clone(), None);
    let run = Run::new(&mut game, &mut resolution);
    f(&run)
}

/// Attempts O(1) closed-form resolution of `count > 1` identical linear effects.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::wildcard_enum_match_arm,
    reason = "closed-form batching handles linear effects; every other effect falls back to peel-one"
)]
fn resolve_linear<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    ability: &'static Ability,
    legal: &TargetPlaces<L>,
    mut effect: &'static Effect,
    count: u64,
) -> Result<BatchOutcome, Full> {
    // Unwrap invariant `Effect::If` conditions (e.g., Scute Swarm's `SIX_OR_MORE_LANDS`).
    while let Effect::If {
        condition,
        then,
        otherwise,
    } = effect
    {
        let holds = with_run(s, t, sink, entry, ability, legal, |run| {
            run.scene().holds(condition)
        });
        let Some(branch) = (if holds { Some(*then) } else { *otherwise }) else {
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            finish_batch(s, sink, true);
            return Ok(BatchOutcome::Resolved);
        };
        if !condition_is_invariant(s, t, entry, condition, branch) {
            return Ok(BatchOutcome::PeelOne);
        }
        effect = branch;
    }

    let replaces = s.replacing().unwrap_or_else(|| t.replaces_any());
    match *effect {
        Effect::GainLife { player, amount } => {
            if !amount_is_invariant(&amount) {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                Ok::<_, Full>((scene.players(player), scene.amount(amount)?.to_u64()))
            })?;
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            crate::coverage::hit(ability);
            if a > 0 {
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    if !rule_change::life_can_change(game.state, game.table, p) {
                        continue;
                    }
                    let cur = game.state.player(p).life().to_i64();
                    let headroom = i64::MAX.saturating_sub(cur).max(0).cast_unsigned();
                    let total = a.saturating_mul(count).min(headroom);
                    if total > 0 {
                        let life_amt =
                            L::Life::try_from_i64(total.cast_signed()).ok_or(Full::here())?;
                        life::gain(&mut game, p, life_amt)?;
                    }
                }
            }
            finish_batch(s, sink, true);
            Ok(BatchOutcome::Resolved)
        }

        Effect::LoseLife { player, amount } => {
            if !amount_is_invariant(&amount) {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                Ok::<_, Full>((
                    scene.players(player),
                    scene.value(amount)?.max(0).cast_unsigned(),
                ))
            })?;
            if a == 0 {
                let _ = s.pop_resolving_entry(t);
                sink.enter_resolution(|| s.stack().len());
                crate::coverage::hit(ability);
                finish_batch(s, sink, true);
                return Ok(BatchOutcome::Resolved);
            }
            // Short-circuit as soon as any affected player hits <= 0 life (see CR 704.5a).
            let mut k = count;
            for p in s.players_in_turn_order(players) {
                if !rule_change::life_can_change(s, t, p) {
                    continue;
                }
                let cur = s.player(p).life().to_i64();
                let needed = if cur <= 0 {
                    1
                } else {
                    cur.cast_unsigned().div_ceil(a)
                };
                k = k.min(needed);
            }
            let popped = pop_or_shrink(s, t, sink, count, k);
            crate::coverage::hit(ability);
            {
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    if !rule_change::life_can_change(game.state, game.table, p) {
                        continue;
                    }
                    let cur = game.state.player(p).life().to_i64();
                    let headroom = cur.saturating_sub(i64::MIN).max(0).cast_unsigned();
                    let total = a.saturating_mul(k).min(headroom);
                    if total > 0 {
                        let life_amt =
                            L::Life::try_from_i64(total.cast_signed()).ok_or(Full::here())?;
                        life::lose(&mut game, p, life_amt)?;
                    }
                }
            }
            finish_batch(s, sink, popped);
            Ok(BatchOutcome::Resolved)
        }

        Effect::DealDamage { to, amount } => {
            if !amount_is_invariant(&amount)
                || matches!(to, Recipients::Divided { .. })
                || s.has_prevention_shields()
                || replaces.replaces(ReplacementKind::Damage)
                || replaces.protects()
                || t.listens_anywhere().hears(EventKind::Damage)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, permanents_spec) = match to {
                Recipients::Players(p) => (Some(p), None),
                Recipients::Permanents(o) => (None, Some(o)),
                Recipients::Both(p, o) => (Some(p), Some(o)),
                Recipients::Divided { .. } => unreachable!(),
            };
            let (a, source, affected_players, affected_perms) =
                with_run(s, t, sink, entry, ability, legal, |run| {
                    let a = run.scene().amount(amount)?.to_u64();
                    let source = run.resolution().needed_source();
                    let ap = players.map(|p| run.scene().players(p));
                    let perm = permanents_spec.map(|o| run.permanents(o));
                    Ok::<_, Full>((a, source, ap, perm))
                })?;
            if a == 0 || source.is_none() {
                let _ = s.pop_resolving_entry(t);
                sink.enter_resolution(|| s.stack().len());
                crate::coverage::hit(ability);
                finish_batch(s, sink, true);
                return Ok(BatchOutcome::Resolved);
            }
            let source = source.expect("checked above");
            let deathtouch = s.permanent(source).is_some()
                && s.derived(source.slot)
                    .keywords
                    .contains(Keywords::DEATHTOUCH);
            let lifelink_controller = (s.permanent(source).is_some()
                && s.derived(source.slot).keywords.contains(Keywords::LIFELINK))
            .then(|| s.controller(source.slot));
            let mut k = count;
            if let Some(ap) = affected_players {
                for p in s.players_in_turn_order(ap) {
                    if !rule_change::life_can_change(s, t, p)
                        || rule_change::protected_from_everything(s, t, p)
                        || lifelink_controller == Some(p)
                    {
                        continue;
                    }
                    let cur = s.player(p).life().to_i64();
                    let needed = if cur <= 0 {
                        1
                    } else {
                        cur.cast_unsigned().div_ceil(a)
                    };
                    k = k.min(needed);
                }
            }
            if let Some(mut perms) = affected_perms {
                while let Some(perm) = s.next_permanent(&mut perms) {
                    let slot = perm.slot();
                    let d = s.derived(slot);
                    if d.types.contains(Types::CREATURE)
                        && !d.keywords.contains(Keywords::INDESTRUCTIBLE)
                    {
                        let tough = d.toughness.to_i64();
                        let marked = s.object(slot).damage().to_i64();
                        let rem = tough.saturating_sub(marked);
                        let needed = if rem <= 0 || deathtouch {
                            1
                        } else {
                            rem.cast_unsigned().div_ceil(a)
                        };
                        k = k.min(needed);
                    } else if d.types.contains(Types::PLANESWALKER) {
                        // see CR 704.5i: a planeswalker with 0 loyalty is put into its graveyard.
                        let loyalty = s.counters_of(slot, CounterKind::Loyalty).to_u64();
                        let needed = if loyalty == 0 { 1 } else { loyalty.div_ceil(a) };
                        k = k.min(needed);
                    }
                }
            }
            let total = a.saturating_mul(k).min(MAX_MULTIPLICITY);
            let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
            let popped = pop_or_shrink(s, t, sink, count, k);
            crate::coverage::hit(ability);
            {
                let mut game = Game::new(s, t, sink);
                if let Some(ap) = affected_players {
                    for p in game.state.players_in_turn_order(ap) {
                        damage::deal(&mut game, source, Recipient::Player(p), total_count, false)?;
                    }
                }
                if let Some(mut perms) = affected_perms {
                    while let Some(perm) = game.state.next_permanent(&mut perms) {
                        damage::deal(
                            &mut game,
                            source,
                            Recipient::Permanent(perm.into()),
                            total_count,
                            false,
                        )?;
                    }
                }
            }
            finish_batch(s, sink, popped);
            Ok(BatchOutcome::Resolved)
        }

        Effect::AddCounters {
            objects,
            kind,
            count: amt,
        } => {
            if !amount_is_invariant(&amt)
                || kind == CounterKind::Lore
                || replaces.replaces(ReplacementKind::Counters)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let (a, mut perms) = with_run(s, t, sink, entry, ability, legal, |run| {
                Ok::<_, Full>((run.scene().amount(amt)?.to_u64(), run.permanents(objects)))
            })?;
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            crate::coverage::hit(ability);
            if a > 0 {
                let total = a.saturating_mul(count).min(MAX_MULTIPLICITY);
                let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                let mut game = Game::new(s, t, sink);
                while let Some(perm) = game.state.next_permanent(&mut perms) {
                    counters::add(&mut game, perm, kind, total_count, true)?;
                }
            }
            finish_batch(s, sink, true);
            Ok(BatchOutcome::Resolved)
        }

        Effect::CreateTokens {
            player,
            token,
            count: amt,
        } => {
            if !amount_is_invariant(&amt)
                || replaces.replaces(ReplacementKind::Tokens)
                || t.listens_anywhere().hears(EventKind::Tokens)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let what: Copiable<L> = tokens::predefined(t, token);
            if !tokens::stack::can_stack(t, &what) {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                Ok::<_, Full>((scene.players(player), scene.amount(amt)?.to_u64()))
            })?;
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            crate::coverage::hit(ability);
            if a > 0 {
                let total = a.saturating_mul(count).min(MAX_MULTIPLICITY);
                let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    tokens::create(&mut game, p, what, total_count, TokenEntry::default())?;
                }
            }
            finish_batch(s, sink, true);
            Ok(BatchOutcome::Resolved)
        }

        Effect::CreateCopies {
            player,
            of: Objects::This,
            count: amt,
            except,
        } => {
            if !amount_is_invariant(&amt)
                || replaces.replaces(ReplacementKind::Tokens)
                || t.listens_anywhere().hears(EventKind::Tokens)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a, what) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                let a = scene.amount(amt)?.to_u64();
                let players = scene.players(player);
                let base = resolve_this_copiable(run, &scene);
                let words = run.state().entry_words(entry);
                let addition = except.map(|ix| Addition::new(entry.card(), entry.face(), ix));
                let what = match addition {
                    Some(add) => base.with_addition_read(add, t, &words)?,
                    None => base,
                }
                .with_flipped_status(t, false);
                Ok::<_, Full>((players, a, what))
            })?;
            if !tokens::stack::can_stack(t, &what) {
                return Ok(BatchOutcome::PeelOne);
            }
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            crate::coverage::hit(ability);
            if a > 0 {
                let total = a.saturating_mul(count).min(MAX_MULTIPLICITY);
                let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    tokens::create(&mut game, p, what, total_count, TokenEntry::default())?;
                }
            }
            finish_batch(s, sink, true);
            Ok(BatchOutcome::Resolved)
        }

        Effect::Mill { player, count: amt } => {
            if !amount_is_invariant(&amt)
                || replaces.replaces(ReplacementKind::Move)
                || t.listens_anywhere().hears(EventKind::PutIntoGraveyard)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                Ok::<_, Full>((scene.players(player), scene.amount(amt)?.to_u64()))
            })?;
            let _ = s.pop_resolving_entry(t);
            sink.enter_resolution(|| s.stack().len());
            crate::coverage::hit(ability);
            if a > 0 {
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    let lib = u64::try_from(game.state.library(p).len()).unwrap_or(u64::MAX);
                    let total = a.saturating_mul(count).min(lib);
                    if total > 0 {
                        let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                        mill::mill(&mut game, p, total_count)?;
                    }
                }
            }
            finish_batch(s, sink, true);
            Ok(BatchOutcome::Resolved)
        }

        Effect::Draw { player, count: amt } => {
            if !amount_is_invariant(&amt)
                || replaces.replaces(ReplacementKind::Draw)
                || replaces.replaces(ReplacementKind::DrawCount)
                || t.listens_anywhere().hears(EventKind::Draw)
            {
                return Ok(BatchOutcome::PeelOne);
            }
            let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                let scene = run.scene();
                Ok::<_, Full>((scene.players(player), scene.amount(amt)?.to_u64()))
            })?;
            if t.format().simultaneous_draws() != SimultaneousDraws::Together
                && s.players_in_turn_order(players).nth(1).is_some()
            {
                return Ok(BatchOutcome::PeelOne);
            }
            if a == 0 {
                let _ = s.pop_resolving_entry(t);
                sink.enter_resolution(|| s.stack().len());
                crate::coverage::hit(ability);
                finish_batch(s, sink, true);
                return Ok(BatchOutcome::Resolved);
            }
            // Short-circuit as soon as the shallowest affected library empties (see CR 704.5b)
            // so a player with a deeper library does not also draw from empty in the same batch.
            let mut k = count;
            for p in s.players_in_turn_order(players) {
                let lib = u64::try_from(s.library(p).len()).unwrap_or(u64::MAX);
                let needed = lib.saturating_add(1).div_ceil(a);
                k = k.min(needed);
            }
            let popped = pop_or_shrink(s, t, sink, count, k);
            crate::coverage::hit(ability);
            {
                let mut game = Game::new(s, t, sink);
                for p in game.state.players_in_turn_order(players) {
                    let lib = u64::try_from(game.state.library(p).len()).unwrap_or(u64::MAX);
                    let total = a.saturating_mul(k).min(lib.saturating_add(1));
                    if total > 0 {
                        let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                        drawing::draw(&mut game, p, total_count)?;
                    }
                }
            }
            finish_batch(s, sink, popped);
            Ok(BatchOutcome::Resolved)
        }

        _ => Ok(BatchOutcome::PeelOne),
    }
}

/// Pops the top stack entry if all `count` copies are being resolved (`k == count`), or shrinks
/// its batch count to `count - k` when short-circuiting early.
fn pop_or_shrink<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    count: u64,
    k: u64,
) -> bool {
    if k < count {
        s.set_top_batch_count(count - k);
        sink.enter_resolution(|| s.stack().len() - 1);
        false
    } else {
        let _ = s.pop_resolving_entry(t);
        sink.enter_resolution(|| s.stack().len());
        true
    }
}

/// Finishes a batched ability resolution: emits `AbilityFinished`, closes the sink resolution
/// scope (emitting `StackDeparture` only when the entry was actually popped), settles captured
/// words, and gives priority to the active player (see CR 117.3b).
fn finish_batch<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, popped: bool) {
    sink.note(Event::AbilityFinished);
    if popped {
        sink.resolved();
        s.settle_captured_words();
    }
    s.give_priority(s.turn().active());
}

/// Whether `amount` does not depend on mutable game state changed by repeated linear resolutions.
fn amount_is_invariant(amount: &Amount) -> bool {
    matches!(amount, Amount::Fixed(_) | Amount::X)
}

/// Resolves the copiable values of `Objects::This` for `Effect::CreateCopies`, falling back to
/// last-known information when the source has left the battlefield (see CR 608.2h).
fn resolve_this_copiable<L: Layout>(run: &Run<'_, '_, L>, scene: &Scene<'_, L>) -> Copiable<L> {
    if let Some(source) = run.resolution().entry.source()
        && run.state().permanent(source).is_some()
    {
        return run.state().copiable(source.slot);
    }
    scene
        .departed_source_copiable()
        .unwrap_or_else(|| Copiable::of_card(run.resolution().entry.card()))
}

/// Whether `ability` mutates only `Objects::This`, so triggers from distinct token slots must
/// keep their own `of.source` instead of coalescing across slots.
pub(crate) fn ability_mutates_self(ability: &Ability) -> bool {
    matches!(ability.body(), Behavior::Data(effect) if mutates_self(effect))
}

/// Pops the top stack entry, or peels 1 copy off a batched entry (`count > 1`) when falling back
/// to per-copy resolution so `count - 1` copies remain on the stack. For a `per_member`
/// self-mutating trigger peeled to 1 copy, splits 1 token off its stacked source so only that
/// member is mutated.
pub(super) fn pop_or_peel<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    ability: Option<&'static Ability>,
) -> Result<(StackEntry<L>, crate::state::DamageShares<L>, bool), Full> {
    let (mut entry, shares, popped) = if L::Batch::SUPPORTED
        && s.stack()
            .last()
            .is_some_and(|entry| entry.batch.count() > 1)
    {
        let (e, sh) = s.peel_top_resolving_entry();
        (e, sh, false)
    } else {
        let (e, sh) = s.pop_resolving_entry(t);
        (e, sh, true)
    };
    if L::Batch::SUPPORTED
        && entry.batch.per_member()
        && ability.is_some_and(ability_mutates_self)
        && let Some(source) = entry.source()
        && s.permanent(source).is_some()
        && s.multiplicity(source.slot) > 1
    {
        let split_slot = s.split_token_stack(source.slot, 1)?;
        let split_ref = s.object_ref(split_slot);
        if let StackItem::Triggered { ref mut of, .. } = entry.item {
            of.source = Some(split_ref);
        }
    }
    Ok((entry, shares, popped))
}

/// Whether `effect` mutates only `Objects::This` (the source permanent itself), so a `per_member`
/// trigger on a token stack applies once to the whole stack when uninterrupted, or once to a
/// split sub-stack when peeled/interrupted.
fn mutates_self(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Modify {
            objects: Objects::This,
            ..
        } | Effect::AddCounters {
            objects: Objects::This,
            ..
        } | Effect::Tap(Objects::This)
            | Effect::Untap(Objects::This)
            | Effect::Destroy {
                objects: Objects::This,
                ..
            }
            | Effect::Exile(Objects::This)
            | Effect::Sacrifice(Objects::This)
    )
}

/// Whether `condition` is guaranteed to remain unchanged across repeated executions of `branch`.
///
/// Covers Scute Swarm's `SIX_OR_MORE_LANDS` check over `CreateCopies(Objects::This)` /
/// `CreateTokens(Insect)` as well as any permanent-count comparison whose filter cannot match
/// the tokens created or whose branch does not add or remove permanents.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "conservatively returns false for any effect that may alter permanent counts"
)]
fn condition_is_invariant<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    condition: &Condition,
    branch: &Effect,
) -> bool {
    let Condition::Compare(
        beryl_card::Amount::Count(Objects::All {
            zone: CardZone::Battlefield,
            filter,
        }),
        Comparison::AtLeast
        | Comparison::AtMost
        | Comparison::Equal
        | Comparison::MoreThan
        | Comparison::LessThan,
        beryl_card::Amount::Fixed(_),
    ) = condition
    else {
        return false;
    };
    match *branch {
        Effect::GainLife { .. }
        | Effect::LoseLife { .. }
        | Effect::Mill { .. }
        | Effect::Draw { .. }
        | Effect::AddCounters { .. }
        | Effect::DealDamage {
            to: Recipients::Players(_),
            ..
        } => true,
        Effect::CreateTokens { token, .. } => {
            let what: Copiable<L> = tokens::predefined(t, token);
            !filter_may_match_types(filter, what.types(t))
        }
        Effect::CreateCopies {
            of: Objects::This, ..
        } => {
            let types = match entry.source() {
                Some(src) if s.permanent(src).is_some() => s.copiable(src.slot).types(t),
                _ => Copiable::<L>::of_card(entry.card()).types(t),
            };
            !filter_may_match_types(filter, types)
        }
        _ => false,
    }
}

/// Conservative check: whether a permanent with printed/copiable `types` could match `filter`.
/// Returns `false` when `filter` requires a type (such as `Types::LAND`) that `types` lacks.
fn filter_may_match_types(filter: &Filter, types: Types) -> bool {
    if let Filter::Types(required) = filter {
        return types.intersects(*required);
    }
    if let Filter::All(parts) = filter {
        return parts.iter().all(|part| filter_may_match_types(part, types));
    }
    true
}
