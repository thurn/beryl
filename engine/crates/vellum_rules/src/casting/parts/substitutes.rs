//! Options for paying the mana cost with objects.
//!
//! Implements: none. Builds the decisions for the costs that `parts` pays.

use vellum_card::mana::HybridCounts as _;
use vellum_kernel::Number as _;
use vellum_kernel::layout::PaymentCost;

use super::super::{delve, outlets};

use super::{
    ActivationPayment, Bitboard, Candidates, Casting, CostAction, DELVE_PART, Full, Funds,
    GameTable, Layout, Measure, OPTIONS, Opt, Queue, StackEntry, State, Zone,
    after_free_substitutes, candidates_through, collapse, collapse_in_order, convoke,
    graveyard_start, itself, mana, part_being_paid, pay_with, payable_with_substitutes, step, top,
    total_cost,
};

/// The answers while paying generic mana with objects (see CR 701.67a): tap one more, while the
/// rest stays payable, or pay what is left with mana, when it can be. Interchangeable ones
/// are one answer (§7.2). The human can also activate a mana ability
/// ([CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g)): "the player then has a
/// chance to activate mana abilities". Empty when there is no choice to make.
pub(super) fn substitute_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let entry = top(s);
    let cost = total_cost(s, t, entry, c)?;
    let activation = ActivationPayment::of_entry(s, t, entry, cost);
    let paying_objects = step(c);
    let left = paying_objects.left;
    let delving = paying_objects.part == DELVE_PART;
    let no_mana = super::forbids_mana(t, entry);
    let (action, chosen) = part_being_paid(t, entry, c);
    if chosen.measure == Measure::ForMana {
        return convoke::options(s, t, c, entry, cost);
    }
    let funds = if no_mana || left == 0 {
        None
    } else {
        Some(Funds::of(s, t, c.player)?)
    };
    let objects = if left > 0 {
        object_options(s, t, c, cost, funds.as_ref(), activation.as_ref())?
    } else {
        Default::default()
    };
    // Delve chooses cards before making mana. With only generic symbols, tapping a source
    // for mana preserves at least as much payment as leaving it untapped.
    let may_activate = !no_mana
        && action == CostAction::Tap
        && s.profile().taps_mana == Some(c.player)
        && c.substituted == 0;
    let manual_mana =
        may_activate && cost.symbols.iter().all(|&n| n.is_zero()) && cost.hybrid.is_empty();
    if objects.is_empty() && !manual_mana {
        return Ok(out);
    }
    let can_end = if delving {
        delve::after_delve_pays(s, t, entry, funds.as_ref(), cost)
    } else if no_mana {
        cost.is_zero()
    } else {
        substitute_mana_payable(s, t, entry, cost, activation.as_ref())?
    };
    if can_end {
        out.push(Opt::Done)?;
    }
    for &o in objects.iter() {
        out.push(o)?;
    }
    // Append the mana choices so existing candidate indices hold.
    if manual_mana {
        mana::waterbend_mana_options(s, t, c.player, &mut out);
    } else if may_activate && !objects.is_empty() && convoke::improvises(action, chosen) {
        convoke::improvise_mana(s, t, c, cost, &objects, &mut out)?;
    }
    if out.as_slice() == [Opt::Done] {
        return Ok(Default::default());
    }
    Ok(out)
}

/// Objects that can make one more payment while leaving the remainder payable.
fn object_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    cost: PaymentCost<L>,
    funds: Option<&Funds<L>>,
    activation: Option<&ActivationPayment<L>>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let entry = top(s);
    let paying_objects = step(c);
    let left = paying_objects.left;
    let delving = paying_objects.part == DELVE_PART;
    let (action, chosen) = part_being_paid(t, entry, c);
    let mut objects: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let able = candidates_through(
        s,
        t,
        c.player,
        itself(entry),
        action,
        chosen,
        s.entry_words(entry),
    ) & !paying_objects.chosen;
    let mut fewer = cost;
    fewer.generic -= L::Mana::from(1);
    // Cards from a graveyard are chosen from the bottom up (see `choices`): each set is
    // one sequence of answers, and a card leaves only those above it to choose after.
    let graveyard = s.graveyard(c.player);
    let from = graveyard_start(graveyard, &paying_objects);
    let (offered, above) = if chosen.zone == Zone::Graveyard {
        let order = graveyard.get(from..).unwrap_or_default();
        let offered = collapse_in_order(s, order.iter().copied().filter(|&g| able.contains(g)));
        (offered, Some(order))
    } else {
        (collapse(s, able), None)
    };
    Candidates::<L>::extend_options(&mut objects, offered, |out, slot| {
        let rest = Bitboard::single(slot);
        let later = match above {
            Some(order) => {
                let i = order
                    .iter()
                    .position(|&g| g == slot)
                    .expect("in the graveyard");
                order[i + 1..]
                    .iter()
                    .copied()
                    .filter(|&g| able.contains(g))
                    .collect()
            }
            None => able,
        };
        let paying = mana::Paying::entry(s, t, entry);
        let keeps = if delving {
            let most = (left - 1).min(u8::try_from(later.count()).unwrap_or(u8::MAX));
            delve::after_delve_pays(s, t, entry, funds, delve::after_delving::<L>(fewer, most))
        } else if let Some(activation) = activation {
            let funds = funds.expect("activation costs can spend mana");
            let after =
                outlets::simulate(s, t, |after, sink| pay_with(after, t, sink, action, slot))?;
            let reduced = after_free_substitutes(
                &after,
                t,
                funds,
                fewer,
                left - 1,
                later,
                activation.exclude | rest,
                paying,
            )?;
            activation.payable(&after, t, reduced)?
        } else if let Some(funds) = funds {
            payable_with_substitutes(s, t, funds, fewer, left - 1, later, rest, paying)
        } else {
            let most = (left - 1).min(u8::try_from((later & !rest).count()).unwrap_or(u8::MAX));
            delve::after_delving::<L>(fewer, most).is_zero()
        };
        if keeps {
            out.push(Opt::Object(slot))?;
        }
        Ok(())
    })?;
    Ok(objects)
}

fn substitute_mana_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    cost: PaymentCost<L>,
    activation: Option<&ActivationPayment<L>>,
) -> Result<bool, Full> {
    if let Some(activation) = activation {
        return activation.payable(s, t, cost);
    }
    mana::payable(
        s,
        t,
        entry.controller(),
        cost,
        Bitboard::EMPTY,
        mana::Paying::entry(s, t, entry),
    )
}
