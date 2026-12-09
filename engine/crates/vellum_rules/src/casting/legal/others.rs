//! The abilities of a permanent other than those of its face up that can be activated: those
//! other objects granted it, and those of the cards under it if it is a merged permanent.
//!
//! Implements: none. Lists the abilities the activation options read besides a face's own.

use crate::card::{Ability, AbilityIx, AbilityKind, ObjectAbility};
use crate::layout::Layout;
use crate::state::{AbilityMask, State};
use crate::table::GameTable;

/// The abilities other objects granted the object in `slot`, and those of the cards under it
/// if it is a merged permanent (see [CR 702.140e]), if `any` card of the game grants one or merges
/// ([`crate::table::Capability::Grants`], [`crate::table::Capability::Merges`]).
///
/// Two effects that grant the same ability give the permanent two instances of it (see
/// [CR 113.2c]): "If an object has multiple instances of the same ability, each
/// instance functions independently." Activating one is activating the same ability as the other,
/// so the two are one candidate, the first granted with that wording ([`State::first_grant_instance`]).
///
/// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
/// [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
pub(super) fn granted<'a, L: Layout>(
    s: &'a State<L>,
    t: &'a GameTable,
    slot: L::Slot,
    any: bool,
    rows: ActivationRows,
) -> impl Iterator<Item = (ObjectAbility, Option<&'static Ability>)> + 'a {
    let held = if any {
        s.granted_to(slot)
    } else {
        L::AbilityMask::default()
    };
    let merges = t.can(crate::table::Capability::Merges);
    let read_other_abilities = any && (held.bits() & rows.lent != 0 || merges);
    let mut selected = if read_other_abilities {
        L::AbilityMask::default()
    } else {
        L::AbilityMask::from_bits(held.bits() & rows.activated)
    };
    let activations = selected;
    let printed = std::iter::from_fn(move || {
        while !selected.is_empty() {
            let at = selected.lowest();
            selected = selected.without_lowest();
            if s.first_grant_at(at, activations) {
                let earlier = L::AbilityMask::from_bits(held.bits() & ((1 << at) - 1));
                let k = u8::try_from(earlier.count()).expect("grant rows under 256");
                let ability = s.grant_rows()[at].ability(t);
                return Some((ObjectAbility::Granted(k), ability));
            }
        }
        None
    });
    let others = read_other_abilities
        .then(|| {
            if merges {
                s.abilities(t, slot)
            } else {
                s.granted_abilities(t, slot)
            }
        })
        .into_iter()
        .flatten()
        .filter(|&(_, a)| a.kind() == AbilityKind::Activated)
        .filter(move |&(ability, a)| match ability {
            ObjectAbility::Granted(k) => s.first_grant_instance(slot, k),
            ObjectAbility::Merged(..) | ObjectAbility::Lent(..) => {
                crate::objects::designation::available(s, slot, a)
            }
            ObjectAbility::Own(_) => false,
        })
        .map(|(ability, a)| (ability, Some(a)));
    printed.chain(others)
}

/// Rows that can supply an activated ability. A lent row can supply one as its source zone
/// changes, and is tracked separately because it does not have a normal grant ordinal.
#[derive(Clone, Copy, Default)]
pub(super) struct ActivationRows {
    activated: u128,
    lent: u128,
}

#[inline(never)]
pub(super) fn activation_rows<L: Layout>(s: &State<L>, t: &GameTable) -> ActivationRows {
    let mut rows = ActivationRows::default();
    for (i, row) in s.grant_rows().iter().enumerate() {
        if row.is_lent() {
            rows.lent |= 1 << i;
        } else if row
            .ability(t)
            .is_some_and(|a| a.kind() == AbilityKind::Activated)
        {
            rows.activated |= 1 << i;
        }
    }
    rows
}

/// Whether the object in `slot` can have an activation from one of these rows, or from
/// the cards under it if it is a merged permanent.
#[inline(never)]
pub(super) fn has_others<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    rows: ActivationRows,
) -> bool {
    has_others_derived(s, t, slot, s.granted_to(slot), rows)
}

/// [`has_others`] of a permanent whose layer results give it the granted abilities in
/// `granted`, for a scan that reads them already.
#[inline]
pub(super) fn has_others_derived<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    granted: L::AbilityMask,
    rows: ActivationRows,
) -> bool {
    let extra = rows.activated | rows.lent;
    (extra != 0 && granted.bits() & extra != 0)
        || (t.can(crate::table::Capability::Merges)
            && s.has(slot, ObjectAbility::Merged(0, AbilityIx::new(0))))
}
