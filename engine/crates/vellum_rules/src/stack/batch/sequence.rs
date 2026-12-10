//! Closed-form batching for `Effect::Sequence` of linear steps (such as drain spells like
//! Tendrils of Agony) and invariance/self-mutation predicates shared with [`super`].
//!
//! Implements: none. Helpers for batched resolution under the parent module's rules.

use vellum_card::{
    Ability, Amount, Behavior, Comparison, Condition, Effect, Objects, Recipients, Types,
    Zone as CardZone,
};
use vellum_kernel::PlayerSet;
use vellum_kernel::stacks::MAX_MULTIPLICITY;
use vellum_kernel::{Number as _, UnsignedNumber as _};

use crate::actions::mill;
use crate::continuous::rule_change;
use crate::filter::Filter;
use crate::fixed::Full;
use crate::game::{Game, life};
use crate::interpret::{Run, Scene};
use crate::layout::Layout;
use crate::query::Copiable;
use crate::replacement::event::{EventKind, ReplacementKind, Sink};
use crate::state::{StackEntry, State, TargetPlaces};
use crate::table::GameTable;
use crate::zones::tokens::{self, TokenEntry};

use super::{BatchOutcome, finish_batch, pop_or_shrink, with_run};

/// Maximum number of linear steps in a single `Effect::Sequence` batched in O(1).
const MAX_SEQUENCE_STEPS: usize = 8;

/// One pre-evaluated linear step inside an `Effect::Sequence`.
#[derive(Clone, Copy)]
enum LinearStep<L: Layout> {
    GainLife {
        players: PlayerSet,
        amount: u64,
    },
    LoseLife {
        players: PlayerSet,
        amount: u64,
    },
    Mill {
        players: PlayerSet,
        amount: u64,
    },
    CreateTokens {
        players: PlayerSet,
        what: Copiable<L>,
        amount: u64,
    },
}

/// Attempts O(1) closed-form resolution of `count > 1` copies of an `Effect::Sequence` whose
/// steps are all linear (`GainLife`, `LoseLife`, `Mill`, `CreateTokens`) with non-overlapping
/// life-gain and life-loss recipients.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::wildcard_enum_match_arm,
    reason = "shares the linear batching context with resolve_linear; non-linear steps fall back to peel-one"
)]
pub(super) fn resolve_sequence<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    ability: &'static Ability,
    legal: &TargetPlaces<L>,
    steps: &'static [Effect],
    count: u64,
) -> Result<BatchOutcome, Full> {
    if steps.is_empty() || steps.len() > MAX_SEQUENCE_STEPS {
        return Ok(BatchOutcome::PeelOne);
    }
    let replaces = s.replacing().unwrap_or_else(|| t.replaces_any());
    let mut evaluated: Vec<LinearStep<L>> = Vec::with_capacity(steps.len());
    let mut gain_players = PlayerSet::NOBODY;
    let mut lose_players = PlayerSet::NOBODY;
    let mut k = count;

    for step in steps {
        match *step {
            Effect::GainLife { player, amount } => {
                if !amount_is_invariant(&amount) {
                    return Ok(BatchOutcome::PeelOne);
                }
                let (players, a) = with_run(s, t, sink, entry, ability, legal, |run| {
                    let scene = run.scene();
                    Ok::<_, Full>((scene.players(player), scene.amount(amount)?.to_u64()))
                })?;
                gain_players = gain_players.union(players);
                evaluated.push(LinearStep::GainLife { players, amount: a });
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
                lose_players = lose_players.union(players);
                if a > 0 {
                    // Short-circuit as soon as any affected player hits <= 0 life (see CR 704.5a).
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
                }
                evaluated.push(LinearStep::LoseLife { players, amount: a });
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
                evaluated.push(LinearStep::Mill { players, amount: a });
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
                evaluated.push(LinearStep::CreateTokens {
                    players,
                    what,
                    amount: a,
                });
            }
            _ => return Ok(BatchOutcome::PeelOne),
        }
    }

    // If the same player both loses and gains life within one copy (e.g., Tendrils targeting
    // yourself), net life change per copy differs from applying all life loss before life gain.
    if s.players_in_turn_order(lose_players)
        .any(|p| gain_players.contains(p))
    {
        return Ok(BatchOutcome::PeelOne);
    }

    let popped = pop_or_shrink(s, t, sink, count, k);
    crate::coverage::hit(ability);
    {
        let mut game = Game::new(s, t, sink);
        for step in evaluated {
            apply_linear_step(&mut game, step, k)?;
        }
    }
    finish_batch(s, t, sink, entry, popped)?;
    Ok(BatchOutcome::Resolved)
}

/// Applies one pre-evaluated [`LinearStep`] scaled by `k` copies.
fn apply_linear_step<L: Layout>(
    game: &mut Game<'_, L>,
    step: LinearStep<L>,
    k: u64,
) -> Result<(), Full> {
    match step {
        LinearStep::GainLife { players, amount: a } if a > 0 => {
            for p in game.state.players_in_turn_order(players) {
                if !rule_change::life_can_rise(game.state, game.table, p) {
                    continue;
                }
                let cur = game.state.player(p).life().to_i64();
                let headroom = i64::MAX.saturating_sub(cur).max(0).cast_unsigned();
                let total = a.saturating_mul(k).min(headroom);
                if total > 0 {
                    let life_amt = L::Life::try_from_i64(total.cast_signed()).ok_or(Full::here())?;
                    life::gain(game, p, life_amt)?;
                }
            }
        }
        LinearStep::LoseLife { players, amount: a } if a > 0 => {
            for p in game.state.players_in_turn_order(players) {
                if !rule_change::life_can_change(game.state, game.table, p) {
                    continue;
                }
                let cur = game.state.player(p).life().to_i64();
                let headroom = cur.saturating_sub(i64::MIN).max(0).cast_unsigned();
                let total = a.saturating_mul(k).min(headroom);
                if total > 0 {
                    let life_amt = L::Life::try_from_i64(total.cast_signed()).ok_or(Full::here())?;
                    life::lose(game, p, life_amt)?;
                }
            }
        }
        LinearStep::Mill { players, amount: a } if a > 0 => {
            for p in game.state.players_in_turn_order(players) {
                let lib = u64::try_from(game.state.library(p).len()).unwrap_or(u64::MAX);
                let total = a.saturating_mul(k).min(lib);
                if total > 0 {
                    let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
                    mill::mill(game, p, total_count)?;
                }
            }
        }
        LinearStep::CreateTokens {
            players,
            what,
            amount: a,
        } if a > 0 => {
            let total = a.saturating_mul(k).min(MAX_MULTIPLICITY);
            let total_count = L::Count::try_from_u64(total).ok_or(Full::here())?;
            for p in game.state.players_in_turn_order(players) {
                tokens::create(game, p, what, total_count, TokenEntry::default())?;
            }
        }
        LinearStep::GainLife { .. }
        | LinearStep::LoseLife { .. }
        | LinearStep::Mill { .. }
        | LinearStep::CreateTokens { .. } => {}
    }
    Ok(())
}

/// Whether `amount` does not depend on mutable game state changed by repeated linear resolutions.
pub(super) fn amount_is_invariant(amount: &Amount) -> bool {
    matches!(amount, Amount::Fixed(_) | Amount::X)
}

/// Resolves the copiable values of `Objects::This` for `Effect::CreateCopies`, falling back to
/// last-known information when the source has left the battlefield (see CR 608.2h).
pub(super) fn resolve_this_copiable<L: Layout>(
    run: &Run<'_, '_, L>,
    scene: &Scene<'_, L>,
) -> Copiable<L> {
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

/// Whether `effect` mutates only `Objects::This` (the source permanent itself), so a `per_member`
/// trigger on a token stack applies once to the whole stack when uninterrupted, or once to a
/// split sub-stack when peeled/interrupted.
pub(super) fn mutates_self(effect: &Effect) -> bool {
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
pub(super) fn condition_is_invariant<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    condition: &Condition,
    branch: &Effect,
) -> bool {
    let Condition::Compare(
        vellum_card::Amount::Count(Objects::All {
            zone: CardZone::Battlefield,
            filter,
        }),
        Comparison::AtLeast
        | Comparison::AtMost
        | Comparison::Equal
        | Comparison::MoreThan
        | Comparison::LessThan,
        vellum_card::Amount::Fixed(_),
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
        Effect::CreateTokens { token, .. } | Effect::CreateTappedTokens { token, .. } => {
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
