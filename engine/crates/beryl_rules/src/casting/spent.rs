//! The mana spent on an activated ability's X, which its effect reads as it resolves: Illusionary
//! Mask's "a creature card in your hand whose mana cost could be paid by some amount of, or all
//! of, the mana you spent on {X}".
//!
//! And the colors of mana spent to cast a spell, which converge reads (`Amount::ColorsSpent`):
//! Prismatic Ending's "if its mana value is less than or equal to the number of colors of mana
//! spent to cast this spell".
//!
//! Implements: none. Records the mana an activation spent and compares a mana cost with it.
//!
//! The record is kept only in a game with such a card ([`Capability::SpentOnX`]), only for an
//! ability whose effect reads it, and only in the `Large` layout, so recording it in a `Small`
//! game is [`Full`] and moves the game to `Large` (`beryl_kernel`'s `SpentMana`). The colors
//! are kept only in a game with a card that reads them ([`Capability::ColorsSpent`]), only for
//! a spell whose face reads them, as a memo of the spell (`beryl_kernel`'s `Memo::ColorsSpent`).

use beryl_card::Node;

use crate::card::{Amount, Behavior, Effect, FaceIx, ManaColor, ManaCost};
use crate::fixed::Full;
use crate::ids::{CardId, Seat};
use crate::layout::Layout;
use crate::state::{CastKind, Casting, ManaAmounts, StackEntry, StackItem, State};
use crate::table::{Capability, GameTable};

/// Whether the effect of `entry`'s ability reads the mana spent on its X.
fn reads_spent<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> bool {
    entry
        .ability_in(t)
        .is_some_and(|ability| match ability.body() {
            Behavior::Data(effect) => effect
                .any(&|instruction| matches!(instruction, Effect::MayCast { within_x: true, .. })),
            Behavior::Custom(_) => false,
        })
}

/// Whether a face of `card` reads the number of colors of mana spent to cast it
/// ([`Amount::ColorsSpent`]), in any of its abilities.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the printed face of the spell being cast"
)]
pub(crate) fn reads_colors_spent(t: &GameTable, card: impl CardId, face: FaceIx) -> bool {
    let mut reads = false;
    for ability in t.def(card).face(face).abilities {
        ability.walk(&mut |node| reads |= matches!(node, Node::Amount(Amount::ColorsSpent)));
    }
    reads
}

/// For a rollout's choice of X for the spell `player` is casting, if it reads the number of
/// colors of mana spent to cast it: the colors their pool and untapped sources could add beyond
/// those its cost's colored symbols require, which is how many more colors a larger X could
/// count. X is chosen before the mana is paid (see CR 601.2b and see CR 601.2g), so Prismatic
/// Ending's {X}{W} is worth no more X than colors besides white. `None` for any other spell,
/// in a game whose cards never read the colors spent, or when inspecting a `Small` state's
/// mana sources exceeds `Small`'s class table: a rollout policy is an infallible heuristic over
/// already-legal options and cannot promote `Small` to `Large`, so falling back to `None` picks
/// the largest legal X without dropping any rule or legal choice.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the printed mana cost of the spell being cast"
)]
pub fn converge_x<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Option<u8> {
    if !t.can(Capability::ColorsSpent) {
        return None;
    }
    let entry = s.stack().last()?;
    let StackItem::Spell { card, face, .. } = entry.item else {
        return None;
    };
    if entry.controller() != player || !reads_colors_spent(t, card, face) {
        return None;
    }
    // Rollout policies are infallible heuristics and do not promote `Small` to `Large`. If
    // `Small`'s mana-source class table is full, returning `None` falls back to picking the
    // largest legal X offered by the decision.
    let available = crate::mana::colors_available(s, t, player).ok()?;
    let symbols = t.def(card).face(face).cost.symbols;
    let required = (0..5)
        .filter(|&k| symbols[k] > 0)
        .fold(0_u8, |colors, k| colors | 1 << k);
    u8::try_from((available & !required).count_ones()).ok()
}

/// The colors among `spent`, mana spent by kind, a bit per color: colorless mana is none.
pub(crate) fn colors_of<N: Copy + Default + PartialEq>(spent: &[N; 6]) -> u8 {
    (0..5)
        .filter(|&k| spent[k] != N::default())
        .fold(0, |colors, k| colors | 1 << k)
}

/// Records `spent`, mana just spent paying the cost of what `c` casts or activates, on its
/// stack entry, if it is an ability whose effect reads it, and its colors, if it is a spell
/// whose face reads them. The ability's mana cost is its {X} alone, so all of it was spent
/// on X. One AND in a game whose cards never read either.
#[inline]
pub(super) fn record<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    c: &Casting<L>,
    spent: [L::Mana; 6],
) -> Result<(), Full> {
    if !t.can_either(Capability::SpentOnX, Capability::ColorsSpent) {
        return Ok(());
    }
    record_read(s, t, c, spent)
}

#[cold]
#[inline(never)]
fn record_read<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    c: &Casting<L>,
    spent: [L::Mana; 6],
) -> Result<(), Full> {
    let entry = s
        .stack()
        .last()
        .expect("the spell or ability being paid for");
    if t.can(Capability::ColorsSpent)
        && let StackItem::Spell { card, face, .. } = entry.item
        && let Some(spell) = entry.spell()
        && reads_colors_spent(t, card, face)
    {
        return s.add_colors_spent(spell.slot, colors_of(&spent));
    }
    if !t.can(Capability::SpentOnX) {
        return Ok(());
    }
    if c.kind != CastKind::Activation || !reads_spent(t, entry) {
        return Ok(());
    }
    for (&color, &amount) in ManaColor::ALL.iter().zip(spent.iter()) {
        if amount != L::Mana::default() {
            s.record_spent_on_x(
                color,
                u8::try_from(beryl_kernel::Number::to_i64(amount)).map_err(|_| Full::here())?,
            )?;
        }
    }
    Ok(())
}

/// [`record`] of one mana of the kind `color`, spent a unit at a time by a manual payment.
#[inline]
pub(super) fn record_one<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    c: &Casting<L>,
    color: ManaColor,
) -> Result<(), Full> {
    let mut spent = [L::Mana::default(); 6];
    spent[color.index()] = L::Mana::from(1);
    record(s, t, c, spent)
}

/// Whether `cost`, a card's mana cost, "could be paid by some amount of, or all of" the mana
/// `spent`: each colored or colorless symbol by mana of its own kind, and the generic part by
/// what is left of any kind. Both the amount and the kinds count, as the card's ruling says:
/// with {U}{U} spent, {U}{U}, {1}{U} and {2} could be paid, and {2}{U} and {G} could not. An {X}
/// in the cost is 0, as it is for a card cast without paying its mana cost (see CR 107.3b).
pub(crate) fn pays(cost: ManaCost, spent: ManaAmounts) -> bool {
    let cost = cost.with_x(0);
    if !cost.hybrid.is_empty() {
        // A hybrid symbol by mana of either of its colors (see CR 107.4e).
        return crate::mana::amounts_pay(spent, cost);
    }
    let mut left: u32 = 0;
    for (&need, &have) in cost.symbols.iter().zip(spent.iter()) {
        if have < need {
            return false;
        }
        left += u32::from(have - need);
    }
    left >= u32::from(cost.generic)
}
