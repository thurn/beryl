//! Whether a card can be cast for its emerge cost: whether some permanent it could sacrifice
//! leaves the reduced total cost payable.
//!
//! Implements: none. Checks emerge's legality for the priority options.
//!
//! The emerge module (`casting::emerge`) owns emerge (see CR 702.119). This check is kept
//! apart so that the check of every other cast is unchanged.

use crate::bitboard::Bitboard;
use crate::card::{Castings, Chosen, Face, FaceIx, ManaCost};
use crate::decision::Refusal;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, GameTable};

use super::super::costs::fit_cost;
use super::super::emerge;
use super::super::mana_payment;
use super::super::targets::{Itself, targetable};
use super::Situation;
use super::payment::pays_fallback;

/// Why the card in `slot` can't be cast as `face` for its emerge cost, whose part `chosen`
/// takes the permanent to sacrifice, with the total cost `base` before that permanent's
/// reduction (see CR 702.119a): "its total cost is reduced by an amount of generic mana equal
/// to the sacrificed creature's mana value." The permanent's own mana counts, since it may tap
/// for mana before it is sacrificed (see CR 601.2g), except where a mana ability would move it.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn refused<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    (slot, face_index, face, costs): (L::Slot, FaceIx, &'static Face, Castings),
    base: ManaCost<u64>,
    increase: u8,
    x: u64,
    chosen: &Chosen,
) -> Option<Refusal<L>> {
    let player = now.player;
    let tries = |by, kept: Bitboard<L::Slot>| {
        let cost = now.apply_spell_cost(s, t, slot, face, x, emerge::reduce(base, by));
        let Ok(cost) = cost.and_then(fit_cost::<L>) else {
            now.probe.mark_incomplete();
            return Some(Refusal::Mana);
        };
        let Some(funds) = now.funds(s, t) else {
            return Some(Refusal::Mana);
        };
        let pays = funds.pays(s, t, cost, kept)
            || (t.can_any([
                Capability::RemembersMana,
                Capability::PricedMana,
                Capability::ManaChanges,
                Capability::PaysWithObjects,
                Capability::Phyrexian,
            ]) && pays_fallback(
                s, t, now, funds, cost, player, slot, face_index, face, costs, increase, false, x,
            ));
        if !pays {
            return Some(Refusal::Mana);
        }
        match mana_payment::whole_cost_payable(s, t, player, slot, face_index, face, costs, cost) {
            Ok(true) => None,
            Ok(false) => Some(Refusal::Cost),
            Err(_) => {
                now.probe.mark_incomplete();
                Some(Refusal::Cost)
            }
        }
    };
    if let Some(refusal) = emerge::refusal(s, t, player, slot, chosen, tries) {
        return Some(refusal);
    }
    (TARGETS
        && !targetable(
            s,
            t,
            face.spell_ability_with(costs),
            player,
            Itself::casting(slot, face_index),
            0,
            None,
        ))
    .then_some(Refusal::Target)
}
