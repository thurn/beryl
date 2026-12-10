//! Stack-aware combat helpers for copy-on-write token stacks in [`crate::layout::Large`].
//!
//! Implements: none. Scales combat declarations and combat damage for stacked tokens.

use vellum_kernel::stacks::{MAX_MULTIPLICITY, TokenMultiplicity as _};
use vellum_kernel::{Number as _, UnsignedNumber as _};

use super::{attack_targets, class_of, declare_attacker, eligible_attackers};
use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::{Pending, State};
use crate::table::GameTable;

/// Peels 1 token off a stacked battlefield token (`multiplicity > 1`) via copy-on-write split,
/// returning the newly split slot. For unstacked objects (and in `Small`), returns `slot` as is.
#[inline]
pub(super) fn peel_one_if_stacked<L: Layout>(
    s: &mut State<L>,
    slot: L::Slot,
) -> Result<L::Slot, Full> {
    if L::Multiplicity::SUPPORTED && s.multiplicity(slot) > 1 {
        return s.split_token_stack(slot, 1);
    }
    Ok(slot)
}

/// How many attackers declaring `slot` adds to [`crate::state::Count::AttackersDeclared`]:
/// its stack multiplicity in `Large`, or 1 in `Small`.
#[inline]
pub(super) fn attacker_count<L: Layout>(s: &State<L>, slot: L::Slot) -> Result<L::Count, Full> {
    if L::Multiplicity::SUPPORTED {
        L::Count::try_from_u64(s.multiplicity(slot)).ok_or(Full::here())
    } else {
        Ok(L::Count::ONE)
    }
}

/// Whether `attack_decision` should offer [`crate::decision::Opt::AttackAll`] for `slot`:
/// always for a stacked token (`multiplicity > 1`), or for an interchangeable class when
/// `groups` is enabled.
#[inline]
pub(super) fn offers_attack_all<L: Layout>(
    s: &State<L>,
    eligible: Bitboard<L::Slot>,
    slot: L::Slot,
    groups: bool,
) -> bool {
    (L::Multiplicity::SUPPORTED && s.multiplicity(slot) > 1)
        || (groups && class_of(s, eligible, slot).count() > 1)
}

/// Applies [`crate::decision::Opt::AttackAll`] for `slot`: declares the entire stack (and any
/// interchangeable attackers when `single_target` and `group_picks` is enabled) in O(distinct
/// stacks) without splitting.
pub(super) fn attack_all<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Result<(), Full> {
    let single_target = attack_targets(s)?.len() == 1;
    let stacked = L::Multiplicity::SUPPORTED && s.multiplicity(slot) > 1;
    let expand_class = single_target
        && !t.can(crate::table::Capability::CombatRequirements)
        && (!stacked || s.profile().group_picks.contains(s.turn().active()));
    if expand_class {
        let class = class_of(s, eligible_attackers::<L, false>(s, t).collect(), slot);
        // Declaring an attacker leaves the battlefield's order as it is.
        for i in 0..s.battlefield().len() {
            let member = s.battlefield()[i];
            if class.contains(member) {
                declare_attacker(s, t, s.permanent_at(member).expect("an eligible attacker"))?;
            }
        }
        s.ask(Pending::DeclareAttackers { attacker: None });
    } else {
        declare_attacker(s, t, s.permanent_at(slot).expect("an eligible attacker"))?;
        let next = if single_target { None } else { Some(slot) };
        s.ask(Pending::DeclareAttackers { attacker: next });
    }
    Ok(())
}

/// Scales a per-token damage amount by a stack's multiplicity in 64-bit safe arithmetic, capping
/// at `MAX_MULTIPLICITY / 2` so subtracting from a player's life total never underflows `i64`.
#[inline]
pub(super) fn scale_damage<L: Layout>(per_token: L::Count, mult: u64) -> L::Count {
    if !L::Multiplicity::SUPPORTED || mult <= 1 {
        return per_token;
    }
    let cap = MAX_MULTIPLICITY / 2;
    let total = per_token.to_u64().saturating_mul(mult).min(cap);
    L::Count::try_from_u64(total).expect("capped damage fits Large::Count")
}

/// Scales a per-token lethal damage threshold by `slot`'s stack multiplicity for trample and
/// combat damage assignment (see [CR 702.19b]).
///
/// [CR 702.19b]: https://yawgatog.com/resources/magic-rules/#R70219b
#[inline]
pub(super) fn lethal_damage_scaled<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    per_token: u64,
) -> L::Count {
    if L::Multiplicity::SUPPORTED {
        let mult = s.multiplicity(slot);
        if mult > 1 {
            let total = per_token.saturating_mul(mult).min(MAX_MULTIPLICITY);
            return L::Count::try_from_u64(total).expect("capped lethal damage fits Large::Count");
        }
    }
    L::Count::try_from_u64(per_token).expect("positive toughness fits the layout's count")
}
