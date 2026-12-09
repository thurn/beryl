//! Resolves the abilities lent by a row of the grant table in game order.
//!
//! Implements: none. Indexes the donors of continuous effects that lend abilities.

use std::ops::ControlFlow;

use vellum_card::{
    Ability, AbilityIx, AbilityKind, FaceIx, Filter, Lends, Lent, LentFrom, Modification, Zone,
};

use crate::bitboard::Bitboard;
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::memos::LinkKind;
use crate::object::{CACHED_LENT, CachedLent, GrantRow, LentAbility, LentSpan};
use crate::state::{GRANTS, State};
use crate::table::GameTable;

/// The [`Lent`] that a lent row of the table of grants names, by its zero-based place among
/// the lending card's [`Modification::Lend`] parts across all faces.
pub(crate) fn lent_spec<L: Layout>(t: &GameTable, row: GrantRow<L>) -> Option<&'static Lent> {
    let target = row.lent_index()?;
    let mut seen = 0usize;
    for face in t.def(row.card).faces {
        for ability in face.abilities {
            if let Some(spec) = ability.layer() {
                for modification in spec.modifications {
                    if let Modification::Lend(lent) = *modification {
                        if seen == target {
                            return Some(lent);
                        }
                        seen += 1;
                    }
                }
            }
        }
    }
    None
}

impl<L: Layout> State<L> {
    /// The abilities lent by one row, indexed in `State::in_game_order` of the donors and
    /// then by each donor's face order. A live read covers rows that cannot be cached.
    #[inline]
    pub(super) fn lent_in_row(
        &self,
        t: &GameTable,
        row: usize,
        k: u8,
    ) -> Option<(L::Card, FaceIx, AbilityIx, &'static Ability)> {
        if !self.is_derived_stale() {
            match self.grants.cached_lent(row, k) {
                CachedLent::Found(entry) => {
                    let (card, face, index) = entry.identity();
                    return Some((
                        card,
                        face,
                        index,
                        &t.def(card).face(face).abilities[index.index()],
                    ));
                }
                CachedLent::Exhausted => return None,
                CachedLent::Uncached => {}
            }
        }
        self.read_lent(t, row, k)
    }

    #[cold]
    #[inline(never)]
    fn read_lent(
        &self,
        t: &GameTable,
        row: usize,
        k: u8,
    ) -> Option<(L::Card, FaceIx, AbilityIx, &'static Ability)> {
        let row = *self.grant_rows().get(row)?;
        let lender = row.lender()?;
        let spec = lent_spec(t, row)?;
        let (pool, filter) = self.lent_pool(lender, spec.from);
        let you = self.controller(lender);
        let words = self.words_of(lender);
        let matching = pool.filter(|slot| filter.matches(self, t, slot, you, &words));
        let mut remaining = usize::from(k);
        self.walk_lent(t, matching, spec.which, |card, face, index, ability| {
            if remaining == 0 {
                return ControlFlow::Break((card, face, index, ability));
            }
            remaining -= 1;
            ControlFlow::Continue(())
        })
        .ok()
        .flatten()
    }

    /// Rebuilds the index after the layers. Types and unconditional filters on cards away
    /// from the battlefield can use it when no layer effect reaches those zones. The zone
    /// and memo mutators mark the layers dirty when a donor enters or leaves a pool, so this
    /// runs again before the index is read. Other filters can read inputs that change between
    /// refreshes and are evaluated by `read_lent`.
    #[inline(never)]
    pub(crate) fn index_lent_abilities(&mut self, t: &GameTable) {
        let mut spans: L::Queue<LentSpan, GRANTS> = Default::default();
        let mut lent: L::Queue<LentAbility<L>, CACHED_LENT> = Default::default();
        let reaches = self.reaches_elsewhere();
        let mut graveyards = None;
        for &row in self.grant_rows() {
            let start = lent.len();
            let span = (|| {
                // A cached graveyard effect reads only the donors. Another copy of that
                // printed effect can use the same span without walking the card definition.
                if let Some((card, part, span)) = graveyards
                    && card == row.card
                    && part == row.grant
                {
                    return Some(span);
                }
                let lender = row.lender()?;
                let spec = lent_spec(t, row)?;
                let (pool, filter) = self.lent_pool(lender, spec.from);
                let matching = if matches!(filter, Filter::Any) {
                    pool
                } else if let Filter::Types(types) = filter
                    && !reaches
                    && (pool & self.in_zone(Zone::Battlefield)).is_empty()
                {
                    // A type filter on a card away from the battlefield reads neither
                    // the lender's text nor its controller.
                    pool.filter(|slot| self.types(t, slot).intersects(types))
                } else {
                    return None;
                };
                let mut mana = false;
                let full = self
                    .walk_lent(t, matching, spec.which, |card, face, index, ability| {
                        let Some(identity) = LentAbility::new(card, face, index) else {
                            return ControlFlow::Break(());
                        };
                        if lent.len() == LentSpan::MAX_END || lent.push(identity).is_err() {
                            return ControlFlow::Break(());
                        }
                        mana |= ability.kind() == AbilityKind::Mana;
                        ControlFlow::Continue(())
                    })
                    .ok()?;
                if full.is_some() {
                    return None;
                }
                let span = LentSpan::new(start, lent.len(), mana);
                if matches!(spec.from, LentFrom::Graveyards(_)) {
                    graveyards = Some((row.card, row.grant, span));
                }
                Some(span)
            })();
            if span.is_none() {
                while lent.len() > start {
                    lent.pop();
                }
            }
            // One span per grant row and the span queue has as many places as the grant table.
            spans.push_bounded(span.unwrap_or_default());
        }
        self.grants.spans = spans;
        self.grants.lent = lent;
    }

    fn lent_pool(&self, lender: L::Slot, from: LentFrom) -> (Bitboard<L::Slot>, Filter) {
        match from {
            LentFrom::ExiledWithThis(filter) => (
                self.linked(LinkKind::ExiledWith, self.object_ref(lender)),
                filter,
            ),
            LentFrom::Graveyards(filter) => (self.in_zone(Zone::Graveyard), filter),
        }
    }

    fn walk_lent<B>(
        &self,
        t: &GameTable,
        matching: Bitboard<L::Slot>,
        which: Lends,
        mut visit: impl FnMut(L::Card, FaceIx, AbilityIx, &'static Ability) -> ControlFlow<B>,
    ) -> Result<Option<B>, Full> {
        if matching.is_empty() {
            return Ok(None);
        }
        let ordered = self.in_game_order(t, matching)?;
        for &slot in ordered.as_slice() {
            let (card, face) = self.definition(slot).record(t);
            for (i, ability) in t.def(card).face(face).abilities.iter().enumerate() {
                let matches = match which {
                    Lends::Activated => {
                        matches!(ability.kind(), AbilityKind::Activated | AbilityKind::Mana)
                    }
                };
                if matches {
                    let index = AbilityIx::new(u8::try_from(i).expect("abilities under 256"));
                    if let ControlFlow::Break(value) = visit(card, face, index, ability) {
                        return Ok(Some(value));
                    }
                }
            }
        }
        Ok(None)
    }
}
