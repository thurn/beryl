//! Casting payability for mana abilities, substitute payments and Phyrexian life.
//!
//! Implements: none. Checks whether a spell's total cost can be paid.

use super::super::costs;
use super::{
    Bitboard, Capability, Castings, Face, FaceIx, Funds, GameTable, Layout,
    OBJECT_PAYMENT_KEYWORDS, Seat, Situation, State, base_spell_cost, convoke, delve, mana,
    rule_change, x_range_start,
};
use vellum_kernel::layout::PaymentCost;

/// Whether `cost` can be paid with restricted mana, objects (see CR 702.66a, see CR 702.51a),
/// or mana from abilities the ordinary source classes cannot express.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn pays_otherwise<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    funds: &Funds<L>,
    cost: PaymentCost<L>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
    face_ref: &Face,
    costs: Castings,
) -> bool {
    if t.can(Capability::RemembersMana)
        && t.restrictions()
            .iter()
            .any(|r| rule_change::accepts(r.cast, face_ref, 0))
    {
        let Some(restricted) = now.restricted(s, t) else {
            return true;
        };
        let has_pool = !s.player(now.player).remembered_mana().is_empty();
        if has_pool
            || restricted
                .iter()
                .any(|r| rule_change::accepts(t.restriction(r.restriction).cast, face_ref, 0))
        {
            let paying = mana::Paying::casting(s, t, slot, face);
            if paying.reads_restrictions(t)
                && funds.pays_restricted_with(s, t, cost, Bitboard::EMPTY, paying, restricted)
            {
                return true;
            }
        }
    }
    if t.can(Capability::PaysWithObjects)
        && ((delve::delves(face_ref)
            && delve::delve_pays(s, t, funds, player, slot, face, costs, cost))
            || convoke::part_of(face_ref).is_some_and(|index| {
                convoke::convoke_pays(s, t, funds, player, slot, face, index, cost)
            }))
    {
        return true;
    }
    t.can_either(Capability::PricedMana, Capability::ManaChanges)
        && funds.pays_casting(s, t, cost, slot, face, &now.rich_sources)
}

/// Out of line: checks the non-plain payment paths (rich/remembered/priced/changed mana,
/// object-paying keywords, and Phyrexian life) only in a game with one of those capabilities.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn pays_fallback<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    funds: &Funds<L>,
    cost: PaymentCost<L>,
    player: Seat,
    slot: L::Slot,
    face_index: FaceIx,
    face: &Face,
    costs: Castings,
    increase: u8,
    free: bool,
    x: u64,
) -> bool {
    ((t.can_either(Capability::RemembersMana, Capability::PricedMana)
        | t.can(Capability::ManaChanges)
        || (t.can(Capability::PaysWithObjects)
            && face.keywords.intersects(OBJECT_PAYMENT_KEYWORDS)))
        && pays_otherwise(
            s, t, now, funds, cost, player, slot, face_index, face, costs,
        ))
        || (t.can(Capability::Phyrexian)
            && phyrexian_cast_symbols(
                s,
                t,
                now,
                slot,
                face_index,
                costs,
                increase,
                free,
                Some(x),
                1,
            )
            .is_some())
}

/// Checks a cost when a spell forbids mana payments. Delve and Phyrexian life can
/// still pay their parts (see CR 702.66a and see CR 107.4f).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn pays_without_spending_mana<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face_index: FaceIx,
    face: &Face,
    costs: Castings,
    cost: PaymentCost<L>,
    increase: u8,
    free: bool,
    x: u64,
) -> bool {
    delve::pays_without_mana(s, t, now.player, slot, face, costs, cost)
        || (cost.phyrexian() > 0
            && phyrexian_cast_symbols(
                s,
                t,
                now,
                slot,
                face_index,
                costs,
                increase,
                free,
                Some(x),
                1,
            )
            .is_some())
}

/// In a game whose cards have a mana ability that works in a hand (`mana::hand`), whether the
/// player can pay `cost` to cast the card in `slot` as `face` without that card's own mana: the
/// card is on the stack before its cost is paid (see [CR 601.2a]): "a player first moves that
/// card ... from where it is to the stack." The funds found once for the decision count it, so
/// a card among them is checked again without it.
///
/// [CR 601.2a]: https://yawgatog.com/resources/magic-rules/#R6012a
#[cold]
#[inline(never)]
pub(super) fn pays_without_itself<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    cost: PaymentCost<L>,
    slot: L::Slot,
    face: FaceIx,
) -> bool {
    !funds.has_source(slot)
        || funds.pays_for(
            s,
            t,
            cost,
            Bitboard::single(slot),
            mana::Paying::casting(s, t, slot, face),
        )
}

/// The least number of Phyrexian symbols (at least `start`) `now.player` must pay with 2 life
/// each to cast `slot`'s `face_index` with `costs`, the given X (or its minimum) and
/// `increase` more generic mana. Each life payment removes those Phyrexian symbols before
/// cost changes apply (see CR 107.4f).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast, as `refused` does (see CR 709.3b)"
)]
pub(super) fn phyrexian_cast_symbols<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face_index: FaceIx,
    costs: Castings,
    increase: u8,
    free: bool,
    x: Option<u64>,
    start: u8,
) -> Option<u8> {
    let player = now.player;
    let face = s.copiable(slot).turned(t, face_index).face(t);
    let x = x.unwrap_or_else(|| u64::from(x_range_start(face, costs, free).unwrap_or(0)));
    let base = base_spell_cost(face, costs, x, increase.into(), free);
    let max = base.phyrexian();
    if max == 0 {
        return (start == 0).then_some(0);
    }
    let no_mana = t.can(Capability::CantSpendMana) && face.cant_spend_mana();
    let funds = if no_mana {
        None
    } else {
        Some(now.funds(s, t)?)
    };
    (start..=mana::life_symbols(s, t, player, max)).find(|&life| {
        let paid = now.apply_spell_cost(s, t, slot, face, x, base.paying_life(life));
        paid.and_then(costs::fit_cost::<L>).is_ok_and(|cost| {
            if let Some(funds) = funds {
                funds.pays(s, t, cost, Bitboard::EMPTY)
                    || pays_otherwise(
                        s, t, now, funds, cost, player, slot, face_index, face, costs,
                    )
            } else {
                delve::pays_without_mana(s, t, player, slot, face, costs, cost)
            }
        })
    })
}
