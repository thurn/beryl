//! The abilities other objects grant a permanent: the rows of the state's table of grants and
//! the hash of the layer results' mask of them (architecture §9).
//!
//! Implements: none. Holds what the layers found granted.

use std::hash::Hash;

use vellum_card::{AbilityIx, FaceIx, GrantIx};

use super::{AbilityMask, Derived};
use crate::ids::CardId;
use crate::layout::{Layout, Queue, Small};
use crate::relayout::{Relayout, card, queue};
use crate::state::GRANTS;

/// The rows the layers assign to borrowers, with an optional index of the abilities of each
/// lending row. Positions compare and hash by the rows because the index can be rebuilt from
/// them and the rest of the state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Grants<L: Layout> {
    pub(crate) rows: L::Queue<GrantRow<L>, GRANTS>,
    pub(crate) lent: L::Queue<LentAbility<L>, CACHED_LENT>,
    pub(crate) spans: L::Queue<LentSpan, GRANTS>,
    /// The rows that may change a borrower's mana abilities.
    pub(crate) mana: L::AbilityMask,
    /// Kinds of unconditional single mana that all mana grants produce, or zero when varied.
    pub(crate) fixed_kinds: u8,
    /// Whether all rows lend abilities, so the iterator can begin with the lent rows.
    pub(crate) only_lent: bool,
}

/// Typical lending rows fit here. The cache does not limit how many abilities may be lent.
pub(crate) const CACHED_LENT: usize = 16;

impl Copy for Grants<Small> {}

impl<L: Layout> Relayout for Grants<L> {
    type In<M: Layout> = Grants<M>;

    fn relayout<M: Layout>(&self) -> Grants<M> {
        let mut result = Grants {
            rows: queue(self.rows.as_slice(), GrantRow::relayout),
            mana: M::AbilityMask::from_bits(self.mana.bits()),
            only_lent: self.only_lent,
            fixed_kinds: self.fixed_kinds,
            ..Grants::default()
        };
        // A shrink may fit the grants but have less room for their index. In that case the
        // queries can read the donors from the zones until the next refresh.
        if self.lent.len() <= M::Queue::<LentAbility<M>, CACHED_LENT>::CAPACITY
            && self.spans.len() <= M::Queue::<LentSpan, GRANTS>::CAPACITY
        {
            result.lent = queue(self.lent.as_slice(), |&a| LentAbility {
                card: card(a.card),
                face_ability: a.face_ability,
            });
            result.spans = queue(self.spans.as_slice(), |&span| span);
        }
        result
    }
}

impl<L: Layout> PartialEq for Grants<L> {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl<L: Layout> Eq for Grants<L> {}

impl<L: Layout> Grants<L> {
    /// The ability at `k` of a lending row, if the row has a cached result.
    #[inline]
    pub(crate) fn cached_lent(&self, row: usize, k: u8) -> CachedLent<L> {
        let Some(span) = self.spans.as_slice().get(row) else {
            return CachedLent::Uncached;
        };
        let end = span.end & !LentSpan::MANA;
        if end == LentSpan::UNCACHED {
            return CachedLent::Uncached;
        }
        let at = usize::from(span.start) + usize::from(k);
        if at < usize::from(end) {
            CachedLent::Found(self.lent.as_slice()[at])
        } else {
            CachedLent::Exhausted
        }
    }

    #[inline]
    pub(crate) fn lent_may_make_mana(&self, row: usize) -> bool {
        self.spans
            .as_slice()
            .get(row)
            .is_none_or(|span| span.end & LentSpan::MANA != 0)
    }
}

pub(crate) enum CachedLent<L: Layout> {
    Uncached,
    Exhausted,
    Found(LentAbility<L>),
}

/// A cached ability printed on a donor's face, in the order a lending effect grants it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LentAbility<L: Layout> {
    card: L::Card,
    /// Two bits for the face and six for the ability's index within it.
    face_ability: u8,
}

const _: () = assert!(size_of::<LentAbility<Small>>() == 2);

impl<L: Layout> LentAbility<L> {
    pub(crate) fn new(card: L::Card, face: FaceIx, index: AbilityIx) -> Option<Self> {
        let face = match face {
            FaceIx::FRONT => 0,
            FaceIx::BACK => 1,
            FaceIx::FUSED => 2,
            FaceIx::DOWN => 3,
            _ => return None,
        };
        // Other faces and ability indices can still be read directly from the donor.
        (index.get() < 64).then_some(Self {
            card,
            face_ability: (face << 6) | index.get(),
        })
    }

    #[inline]
    pub(crate) fn identity(self) -> (L::Card, FaceIx, AbilityIx) {
        let faces = [FaceIx::FRONT, FaceIx::BACK, FaceIx::FUSED, FaceIx::DOWN];
        let face = faces[usize::from(self.face_ability >> 6)];
        let index = AbilityIx::new(self.face_ability & 0x3f);
        (self.card, face, index)
    }
}

impl<L: Layout> Default for LentAbility<L> {
    fn default() -> Self {
        Self {
            card: L::Card::FIRST,
            face_ability: 0,
        }
    }
}

/// Where one row's abilities lie in [`Grants::lent`]. The high bit tracks whether the row
/// may grant mana. An uncached row always may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LentSpan {
    start: u8,
    end: u8,
}

impl LentSpan {
    const MANA: u8 = 0x80;
    const UNCACHED: u8 = 0x7f;
    pub(crate) const MAX_END: usize = Self::UNCACHED as usize - 1;

    pub(crate) fn new(start: usize, end: usize, mana: bool) -> Self {
        debug_assert!(start <= end && end <= Self::MAX_END);
        Self {
            start: u8::try_from(start).expect("a cached start fits in u8"),
            end: u8::try_from(end).expect("a cached end fits in u8")
                | if mana { Self::MANA } else { 0 },
        }
    }
}

impl Default for LentSpan {
    fn default() -> Self {
        Self {
            start: 0,
            end: Self::UNCACHED | Self::MANA,
        }
    }
}

/// An ability one card grants to other objects: the card's game index and the index into its
/// front face's [`vellum_card::Face::grants`] (§9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GrantRef<L: Layout = Small> {
    pub card: L::Card,
    pub grant: GrantIx,
}

/// One row of the state's table of grants ([`crate::state::State::grant_rows`]): one effect
/// in effect that grants an ability, which the layers wrote as its layer 6 change applied. The
/// permanents it grants the ability to have its bit in their [`Derived::granted`]. Two
/// permanents whose static abilities grant the same ability are two rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GrantRow<L: Layout = Small> {
    /// The game index of the card the ability is printed on.
    pub card: L::Card,
    /// The index of the ability among its card's front face's [`vellum_card::Face::grants`].
    pub grant: GrantIx,
    /// Where the effect that grants it comes from.
    pub source: GrantSource<L>,
}

/// Bit in [`GrantRow::grant`] that marks a row as lending abilities from other cards
/// ([`vellum_card::Modification::Lend`]) rather than granting one from [`vellum_card::Face::grants`].
const LENT_BIT: u8 = 0x80;

impl<L: Layout> GrantRow<L> {
    /// A row for a static ability of `lender`, printed on `card`, that lends abilities from
    /// other cards: `lent_ix` is its zero-based place among `card`'s [`vellum_card::Modification::Lend`]
    /// parts across all faces.
    #[inline]
    pub fn lent(card: L::Card, lender: L::Slot, lent_ix: u8) -> Self {
        debug_assert!(lent_ix < LENT_BIT, "at most 128 lending parts per card");
        GrantRow {
            card,
            grant: GrantIx::new(LENT_BIT | lent_ix),
            source: GrantSource::Permanent(lender),
        }
    }

    /// Whether this row lends abilities from other cards ([`vellum_card::Modification::Lend`])
    /// rather than granting one from [`vellum_card::Face::grants`].
    #[inline]
    pub fn is_lent(self) -> bool {
        self.grant.get() & LENT_BIT != 0
    }

    /// For a lent row, the zero-based place of its [`vellum_card::Modification::Lend`] part
    /// among `self.card`'s faces.
    #[inline]
    pub fn lent_index(self) -> Option<usize> {
        self.is_lent()
            .then(|| usize::from(self.grant.get() & !LENT_BIT))
    }

    /// For a lent row, the permanent whose static ability lends the abilities.
    #[inline]
    pub fn lender(self) -> Option<L::Slot> {
        match self.source {
            GrantSource::Permanent(slot) if self.is_lent() => Some(slot),
            GrantSource::Permanent(_) | GrantSource::Effect(_) => None,
        }
    }

    /// The ability the row grants, if it is a normal grant and not a lent row.
    #[inline]
    pub fn as_grant_ref(self) -> Option<GrantRef<L>> {
        (!self.is_lent()).then_some(GrantRef {
            card: self.card,
            grant: self.grant,
        })
    }

    /// The ability the row grants.
    #[inline]
    pub fn grant_ref(self) -> GrantRef<L> {
        debug_assert!(!self.is_lent(), "lent row has no GrantRef");
        GrantRef {
            card: self.card,
            grant: self.grant,
        }
    }

    /// The granted ability printed on its granting card's front face, or `None` for a lent row.
    #[inline]
    pub fn ability(self, t: &crate::table::GameTable) -> Option<&'static vellum_card::Ability> {
        let grant = self.as_grant_ref()?;
        Some(&t.def(grant.card).front().grants[grant.grant.index()])
    }
}

const _: () = assert!(size_of::<GrantRow<Small>>() == 4);

/// Filler for the table's unused places.
impl<L: Layout> Default for GrantRow<L> {
    fn default() -> Self {
        GrantRow {
            card: L::Card::FIRST,
            grant: GrantIx::new(0),
            source: GrantSource::Effect(L::Index::default()),
        }
    }
}

/// Where the effect of a [`GrantRow`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GrantSource<L: Layout = Small> {
    /// A static ability of the permanent in this slot, or an exception of the copy effect
    /// that made its copiable values.
    Permanent(L::Slot),
    /// The zero-based index of a resolved effect from [`crate::state::State::layer_effects`].
    Effect(L::Index),
}

impl<L: Layout> Grants<L> {
    /// Classifies mana grants once after the last layer pass.
    pub(crate) fn summarize_mana(&mut self, t: &crate::table::GameTable) {
        use crate::table::{has_dynamic_kinds, is_sacrificed, is_simple};

        let mut rows = 0;
        let mut common = None;
        let mut only_lent = !self.rows.is_empty();
        for (i, &row) in self.rows.iter().enumerate() {
            let lent = row.is_lent();
            only_lent &= lent;
            let kinds = if lent {
                if !self.lent_may_make_mana(i) {
                    continue;
                }
                0
            } else {
                let a = row.ability(t).expect("a normal grant");
                if is_simple(a) {
                    let makes = a.produces();
                    if a.only_if_you_control().is_none()
                        && makes.amount == 1
                        && !has_dynamic_kinds(a)
                    {
                        makes.colors
                    } else {
                        0
                    }
                } else if is_sacrificed(a) {
                    0
                } else {
                    continue;
                }
            };
            rows |= 1 << i;
            common = Some(match common {
                None => kinds,
                Some(previous) if previous == kinds => kinds,
                Some(_) => 0,
            });
        }
        self.mana = L::AbilityMask::from_bits(rows);
        self.fixed_kinds = common.unwrap_or(0);
        self.only_lent = only_lent;
    }
}

/// The fields in order, as a derived `Hash` would, but that a permanent granted nothing
/// hashes its grants as the four empty slots they replaced did, so that a game with no
/// grant keeps the hash the benchmark pins. A permanent granted something hashes its mask,
/// and the state hashes the rows it names ([`crate::state::State`]'s `Hash`).
impl<L: Layout> Hash for Derived<L> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        let Derived {
            power,
            toughness,
            types,
            supertypes,
            colors,
            controller,
            protection,
            keywords,
            subtypes,
            granted,
            lost,
        } = *self;
        power.hash(h);
        toughness.hash(h);
        types.hash(h);
        supertypes.hash(h);
        colors.hash(h);
        controller.hash(h);
        protection.hash(h);
        keywords.hash(h);
        subtypes.hash(h);
        if granted.is_empty() {
            [None::<GrantRef<L>>; 4].hash(h);
        } else {
            granted.bits().hash(h);
        }
        lost.hash(h);
    }
}
