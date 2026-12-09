//! Casting prohibitions that can depend on the proposed mana value of a spell.
//!
//! Implements: none. Reads rules already in force (see CR 601.3).

use std::cell::Cell;

use vellum_card::{Amount, Governed, Types};

use crate::card::Face;
use crate::filter::Filter;
use crate::ids::Seat;
use crate::layout::{Layout, UnsignedNumber as _};
use crate::state::{Count, RuleKind, State, TurnFlag};
use crate::table::GameTable;

use super::{accepts, spells_of};

/// The scratch state of a cast probe. The land count and capacity marker share one cell
/// so building an ordinary priority decision initializes one field.
pub(crate) struct CastProbe(Cell<i64>);

impl CastProbe {
    const UNCOUNTED: i64 = -1;
    const INCOMPLETE: i64 = -2;

    pub(crate) const fn new() -> Self {
        Self(Cell::new(Self::UNCOUNTED))
    }

    pub(crate) fn mark_incomplete(&self) {
        self.0.set(Self::INCOMPLETE);
    }

    pub(crate) fn incomplete(&self) -> bool {
        self.0.get() == Self::INCOMPLETE
    }

    fn lands<L: Layout>(&self, s: &State<L>, player: Seat) -> u64 {
        let cached = self.0.get();
        if cached >= 0 {
            return cached.cast_unsigned();
        }

        let count = s
            .permanents_with_derived()
            .filter(|(_, d)| d.controller == player && d.types.intersects(Types::LAND))
            .map(|(slot, _)| s.multiplicity(slot))
            .fold(0, u64::saturating_add)
            .min(i64::MAX.cast_unsigned());
        if cached == Self::UNCOUNTED {
            self.0.set(count.cast_signed());
        }
        count
    }
}

/// The prohibition for a particular proposed X (see [CR 202.3e]): "X is treated as the
/// number chosen for it while the object is on the stack." The face's mana cost supplies
/// its mana value (see [CR 202.3]), including when the player pays an alternative cost.
///
/// [CR 202.3]: https://yawgatog.com/resources/magic-rules/#R2023
/// [CR 202.3e]: https://yawgatog.com/resources/magic-rules/#R2023e
#[inline(never)]
pub(crate) fn prohibits_cast_at_x<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    face: &Face,
    x: u64,
    probe: &CastProbe,
) -> bool {
    let rules = s.rules_for(player).common(t.rules_of(RuleKind::CantCast));
    if rules.is_empty() {
        return false;
    }
    if !rules.common(t.rules_of_every_spell()).is_empty() {
        return true;
    }
    let lands = || probe.lands(s, player);
    rules.iter().any(|id| {
        let rule = t.rule(id);
        if let Governed::SpellCap { spells, limit } = rule.what {
            // See CR 601.3: a rule can prohibit beginning to cast the spell.
            accepts(spells, face, 0)
                && if spells == Filter::Any {
                    s.counted(Count::SpellsCast, player).to_u32_saturating() >= u32::from(limit)
                } else {
                    limit == 0 || s.turn_flagged(TurnFlag::NoncreatureSpellCast, player)
                }
        } else {
            prohibits_face(spells_of(rule), face, x, &lands)
        }
    })
}

/// A cast restriction combines printed characteristics with the proposed mana value.
/// Only the upper limit reads the proposed X, so crossing it can only add a prohibition.
fn prohibits_face(filter: Filter, face: &Face, x: u64, lands: &impl Fn() -> u64) -> bool {
    if let Filter::ManaValueGreaterThan(amount) = filter {
        let limit = if let Amount::Fixed(n) = amount {
            u64::from(*n)
        } else {
            debug_assert!(amount.counts_casters_lands());
            lands()
        };
        face.cost.total(x) > limit
    } else if let Filter::All(filters) = filter {
        filters
            .iter()
            .all(|&filter| prohibits_face(filter, face, x, lands))
    } else if let Filter::AnyOf(filters) = filter {
        filters
            .iter()
            .any(|&filter| prohibits_face(filter, face, x, lands))
    } else {
        accepts(filter, face, 0)
    }
}
