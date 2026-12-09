//! Manual payment helpers for priced and multi-term mana abilities.
//!
//! Implements: none. Supports `mana::manual::manual_options` and `manual_pay` in rich mana games.

use vellum_card::mana::SymbolCount;
use vellum_kernel::Number as _;

use crate::bitboard::Bitboard;
use crate::card::{ManaColor, ManaCost, ObjectAbility};
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Table};
use crate::replacement::event::Sink;
use crate::state::State;
use crate::table::GameTable;

use super::super::pool::{helps, pay_unit};
use super::super::remembered::Paying;
use super::super::sources::Sources;
use super::super::{CLASSES, KINDS};
use super::{
    RichSupply, activate_extra_step, each_pool_payment, pays_from_state, pays_from_state_with,
};

/// Offers priced and multi-term mana abilities whose price is payable from the pool and, if
/// `filtered`, that leave `remaining` payable afterwards.
#[cold]
#[inline(never)]
pub(in crate::mana) fn manual_extra_options<
    L: Layout,
    N: vellum_kernel::UnsignedNumber,
    S: SymbolCount,
>(
    remaining: ManaCost<N, S>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    filtered: bool,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    for (ei, extra) in sources.extras.iter().enumerate() {
        let slot = extra.members.min(|s| s).expect("an extra has a member");
        let mut extra_used = [0u8; CLASSES];
        extra_used[ei] = 1;
        for act in &extra.activations {
            let mut ok = !filtered && super::super::amounts_pay(pool, act.price);
            each_pool_payment(pool, act.price, &mut |_, pool_after_price| {
                if ok {
                    return Ok(false);
                }
                act.each_made_split(&mut |made, restricted_made| {
                    let mut after = pool_after_price;
                    for (a, &m) in after.iter_mut().zip(&made) {
                        *a = a.checked_add(m).ok_or(Full::here())?;
                    }
                    let mut spare = RichSupply::NONE;
                    for (k, &n) in restricted_made.iter().enumerate() {
                        if !n.is_zero() {
                            spare.add(1 << k, n.to_i64());
                        }
                    }
                    ok = pays_from_state_with(
                        after,
                        sources,
                        &Table::filled(0),
                        0,
                        &extra_used,
                        None,
                        remaining,
                        &spare,
                    )?;
                    Ok(!ok)
                })
            })?;
            if !ok {
                continue;
            }
            let option = if let Some(ability) = act.ability {
                Opt::Activate { slot, ability }
            } else {
                let kind = act.intrinsic.trailing_zeros() as usize;
                Opt::Mana {
                    slot,
                    color: ManaColor::ALL[kind],
                }
            };
            if !out.as_slice().contains(&option) {
                out.push(option)?;
            }
        }
    }
    Ok(())
}

/// Whether spending one unit of `color` toward `remaining` after tapping a source leaves the rest
/// of `remaining` payable.
#[cold]
#[inline(never)]
pub(in crate::mana) fn manual_can_spend_after<
    L: Layout,
    N: vellum_kernel::UnsignedNumber,
    S: SymbolCount,
>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    remaining: ManaCost<N, S>,
    color: ManaColor,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> Result<bool, Full> {
    if !helps(remaining, color.index()) {
        return Ok(false);
    }
    let sources = Sources::of(s, t, player, exclude, paying)?;
    let mut rest = remaining;
    pay_unit(&mut rest, color.index());
    let mut pool = s.player(player).mana().amounts();
    if pool[color.index()].is_zero() {
        return Ok(true);
    }
    pool[color.index()] -= L::Mana::ONE;
    Ok(sources.units(pool, &Table::filled(0)).pays(rest)
        || pays_from_state(pool, &sources, &Table::filled(0), 0, &[0; CLASSES], rest)?)
}

/// Performs an offered `Opt::Activate` of a priced or multi-term mana ability: pays its price
/// from the pool in a way that leaves `remaining` payable, taps its source and adds its mana.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(in crate::mana) fn manual_pay_extra<
    L: Layout,
    N: vellum_kernel::UnsignedNumber,
    S: SymbolCount,
>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    remaining: ManaCost<N, S>,
    slot: L::Slot,
    ability: ObjectAbility,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> Result<(ManaCost<N, S>, Option<ManaColor>), Full> {
    let sources = Sources::of(s, t, player, exclude, paying)?;
    let pool = s.player(player).mana().amounts();
    let (ei, extra) = sources
        .extras
        .iter()
        .enumerate()
        .find(|(_, extra)| extra.members.contains(slot))
        .expect("an offered extra mana source");
    let mut activations = extra
        .activations
        .iter()
        .filter(|a| a.ability == Some(ability));
    let first = activations.next().expect("an offered extra mana ability");
    let mut extra_used = [0u8; CLASSES];
    extra_used[ei] = 1;
    let payment = |act: &super::RichActivation<L::Mana>| {
        payment_after_activation(act, pool, &sources, &extra_used, remaining)
    };
    let (act, (price_spend, made, restricted_made)) = if let Some((base, _)) = first.replacement {
        let mut choices = Vec::new();
        let mut allowed = Vec::new();
        for act in std::iter::once(first).chain(activations) {
            let (_, product) = act
                .replacement
                .expect("the ability uses the same replacements");
            let (payable, plan) = payment(act)?;
            if payable {
                allowed.push(product);
            }
            choices.push((act, product, plan));
        }
        let changes = super::super::changes::matching(s, t, slot)?;
        let product = changes.choose_from(s, sink, player, base, &allowed)?;
        let (act, _, plan) = choices
            .into_iter()
            .find(|&(_, result, _)| result == product)
            .expect("every legal replacement outcome is planned");
        (act, plan)
    } else {
        (first, payment(first)?.1)
    };
    sink.together();
    let activated = activate_extra_step(
        s,
        t,
        sink,
        player,
        slot,
        act,
        price_spend,
        made,
        restricted_made,
    );
    sink.apart();
    activated?;
    Ok((remaining, None))
}

type ActivationPayment<M> = ([u32; KINDS], [M; KINDS], [M; KINDS]);

/// Finds a pool payment and production that leave the rest of the cost payable.
fn payment_after_activation<L: Layout, N: vellum_kernel::UnsignedNumber, S: SymbolCount>(
    act: &super::RichActivation<L::Mana>,
    pool: [L::Mana; KINDS],
    sources: &Sources<L>,
    extra_used: &[u8; CLASSES],
    remaining: ManaCost<N, S>,
) -> Result<(bool, ActivationPayment<L::Mana>), Full> {
    let mut chosen = None;
    // A payment with outlets tries each option and keeps those after which the rest is still
    // payable (`casting::outlets`), which the test below cannot see: there, any way to pay the
    // price is tried.
    let mut first = None;
    each_pool_payment(pool, act.price, &mut |price_spend, pool_after_price| {
        act.each_made_split(&mut |made, restricted_made| {
            first.get_or_insert((price_spend, made, restricted_made));
            let mut after = pool_after_price;
            for (a, &m) in after.iter_mut().zip(&made) {
                *a = a.checked_add(m).ok_or(Full::here())?;
            }
            let mut spare = RichSupply::NONE;
            for (k, &n) in restricted_made.iter().enumerate() {
                if !n.is_zero() {
                    spare.add(1 << k, n.to_i64());
                }
            }
            if pays_from_state_with(
                after,
                sources,
                &Table::filled(0),
                0,
                extra_used,
                None,
                remaining,
                &spare,
            )? {
                chosen = Some((price_spend, made, restricted_made));
                return Ok(false);
            }
            Ok(true)
        })
    })?;
    Ok((
        chosen.is_some(),
        chosen.or(first).expect("a pool payment of the price"),
    ))
}
