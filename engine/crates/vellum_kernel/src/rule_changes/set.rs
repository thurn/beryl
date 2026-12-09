//! A game's rule changes by number ([`RuleId`]) and sets of them in one word ([`Rules`]).
//!
//! Implements: none. Numbers and sets of the rule changes a game's cards name.

/// The number of a rule change in a game: its place among those the game's cards name, in
/// order of first appearance ([`crate::GameTable::rule`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RuleId(pub(super) u8);

impl RuleId {
    #[inline]
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// A set of a game's rule changes, a bit for each [`RuleId`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rules(u64);

impl Rules {
    /// The rule changes a game can number: a game whose cards name more has no table
    /// ([`super::Unchecked::Rules`]).
    pub const CAPACITY: usize = u64::BITS as usize;

    pub const NONE: Rules = Rules(0);

    /// The set with `rule` in it too.
    #[inline]
    #[must_use]
    pub const fn with(self, rule: RuleId) -> Rules {
        Rules(self.0 | 1 << rule.0)
    }

    #[inline]
    #[must_use]
    pub const fn union(self, other: Rules) -> Rules {
        Rules(self.0 | other.0)
    }

    /// The rule changes in both sets.
    #[inline]
    #[must_use]
    pub const fn common(self, other: Rules) -> Rules {
        Rules(self.0 & other.0)
    }

    /// The rule changes of this set that are not in `other`.
    #[inline]
    #[must_use]
    pub const fn without(self, other: Rules) -> Rules {
        Rules(self.0 & !other.0)
    }

    #[inline]
    pub const fn contains(self, rule: RuleId) -> bool {
        self.0 & (1 << rule.0) != 0
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Its rule changes, in the order the game numbered them.
    #[inline]
    pub fn iter(self) -> impl Iterator<Item = RuleId> {
        let mut left = self.0;
        std::iter::from_fn(move || {
            (left != 0).then(|| {
                let id = u8::try_from(left.trailing_zeros()).expect("a rule bit fits in u8");
                left &= left - 1;
                RuleId(id)
            })
        })
    }
}
