//! A bound on everything a player could pay with, found without building their sources.
//!
//! Implements: none. Answers the rich path's payability check early in `mana::rich`.

use vellum_card::mana::{HybridCounts as _, SymbolCount};

use crate::bitboard::Bitboard;
use crate::card::{AbilityKind, Amount, CostAction, ManaCost};
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, GameTable, removed_counter};

use super::super::pool::Funds;
use super::super::remembered::Paying;
use super::super::sources::{can_tap, controlled, may_have_rich_mana};

/// Whether `cost` needs more mana than the player whose plain funds are `funds` could make
/// with every source at once: their pool and plain sources, as `funds` counts them, and the
/// most that one activation of each other permanent's mana abilities makes, as Talon Gates of
/// Madara's {1}, {T} ability makes one. Then the rich path cannot pay it either: it finds the
/// same bound after it builds every source's activations (`beyond_reach`), which costs a
/// payment check many times more. With a priced mana ability on the battlefield, most of the
/// checks the plain path fails are of spells the player cannot afford at all.
///
/// `false` where the bound is unknown: for a cost with Phyrexian symbols, which life may pay,
/// in a game with a mana-changing effect, which adds to what sources make, for a payment that
/// may spend restricted mana, which `funds` does not count, and with a mana ability whose
/// amount is counted. `exclude` is read only to check the answer in debug builds.
pub(in crate::mana) fn out_of_reach<L: Layout>(
    funds: &Funds<L>,
    s: &State<L>,
    t: &GameTable,
    cost: ManaCost<impl vellum_kernel::UnsignedNumber, impl SymbolCount>,
    exclude: Bitboard<L::Slot>,
    paying: Paying<L>,
) -> bool {
    if cost.hybrid.phyrexian() > 0 || t.can(Capability::ManaChanges) || paying.reads_restrictions(t)
    {
        return false;
    }
    let need = cost.total(0);
    let mut most = funds.units.total();
    if most >= need {
        return false;
    }
    let player = funds.player();
    let alternatives = t.can(Capability::SacrificeAlternative);
    // The permanents `Sources::of` would collect activations of: those the plain scan left
    // out that may have such an ability, and can tap or sacrifice themselves for mana.
    for (slot, d) in controlled(s, player) {
        if funds.has_source(slot)
            || !(alternatives || can_tap(s, player, slot, d))
            || !may_have_rich_mana(s, t, slot)
        {
            continue;
        }
        let Some(made) = most_made(s, t, slot) else {
            return false;
        };
        most = most.saturating_add(made);
        if most >= need {
            return false;
        }
    }
    debug_assert!(
        super::super::sources::Sources::of(s, t, player, exclude, paying).is_ok_and(|sources| {
            super::pays_with_sources(s, player, cost, &sources) == Ok(false)
        }),
        "a cost beyond every source's reach is unpayable on the rich path"
    );
    true
}

/// The most mana one activation of a mana ability of the permanent in `slot` makes, with the
/// intrinsic mana ability of a basic land type making one: at least an activation's total as
/// the rich path counts it (`RichActivation::total_mana`) in a game with no mana-changing
/// effect. A mana ability without {T} whose cost removes a counter from the permanent
/// ([`removed_counter`]) adds what it makes once for each such counter, as the rich path may
/// activate it that many times beside the permanent's other abilities. `None` if an ability
/// makes a counted amount.
fn most_made<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> Option<u64> {
    let mut most = u64::from(s.intrinsic_mana(t, slot) != 0);
    let mut repeated = 0u64;
    for (_, a) in s.abilities(t, slot) {
        if a.kind() != AbilityKind::Mana {
            continue;
        }
        let mut made = 0u64;
        for term in a.product() {
            let Amount::Fixed(n) = term.amount else {
                return None;
            };
            made = made.saturating_add(u64::from(n));
        }
        match removed_counter(a) {
            Some(kind) if !a.cost().does(CostAction::Tap) => {
                let n = vellum_kernel::UnsignedNumber::to_u64(s.counters_of(slot, kind));
                repeated = repeated.saturating_add(made.saturating_mul(n));
            }
            _ => most = most.max(made),
        }
    }
    Some(most.saturating_add(repeated))
}
