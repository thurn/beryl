//! [`Capabilities`]: a set of [`Capability`] in two words.
//!
//! Implements: none. Holds which game mechanics the current card pool can use.

use super::Capability;

/// A set of [`Capability`], one bit each, in two 64-bit words. A capability's word index is a
/// constant wherever it is named, so testing one ([`Capabilities::contains`]) reads one word
/// and is one AND.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Capabilities([u64; 2]);

impl Capabilities {
    /// The set of no capability.
    pub const NONE: Capabilities = Capabilities([0; 2]);

    /// How many capabilities a set can hold.
    pub const BITS: u32 = 2 * u64::BITS;

    /// The set of `capability` alone.
    #[inline]
    #[must_use]
    pub const fn of(capability: Capability) -> Capabilities {
        let (word, mask) = capability.word_and_mask();
        let mut words = [0; 2];
        words[word] = mask;
        Capabilities(words)
    }

    /// The capabilities in either set.
    #[inline]
    #[must_use]
    pub const fn union(self, other: Capabilities) -> Capabilities {
        Capabilities([self.0[0] | other.0[0], self.0[1] | other.0[1]])
    }

    /// Whether the set has `capability`.
    #[inline]
    #[must_use]
    pub const fn contains(self, capability: Capability) -> bool {
        let (word, mask) = capability.word_and_mask();
        self.0[word] & mask != 0
    }

    /// Whether the two sets share a capability.
    #[inline]
    #[must_use]
    pub const fn intersects(self, other: Capabilities) -> bool {
        (self.0[0] & other.0[0]) | (self.0[1] & other.0[1]) != 0
    }

    /// Whether the set has every capability of `other`.
    #[inline]
    #[must_use]
    pub const fn contains_all(self, other: Capabilities) -> bool {
        self.0[0] & other.0[0] == other.0[0] && self.0[1] & other.0[1] == other.0[1]
    }

    /// The set of `capability` if `yes`, else the empty set.
    #[inline]
    #[must_use]
    pub const fn when(yes: bool, capability: Capability) -> Capabilities {
        if yes {
            Self::of(capability)
        } else {
            Self::NONE
        }
    }
}

impl core::ops::BitOr for Capabilities {
    type Output = Capabilities;

    #[inline]
    fn bitor(self, other: Capabilities) -> Capabilities {
        self.union(other)
    }
}

impl core::ops::BitOrAssign for Capabilities {
    #[inline]
    fn bitor_assign(&mut self, other: Capabilities) {
        *self = self.union(other);
    }
}

impl Capability {
    /// The index of the word that holds this capability's bit, and the bit's mask in it.
    #[inline]
    const fn word_and_mask(self) -> (usize, u64) {
        let n = self as u32;
        ((n / u64::BITS) as usize, 1 << (n % u64::BITS))
    }

    /// The set of this capability alone.
    #[inline]
    pub(in crate::table) const fn bit(self) -> Capabilities {
        Capabilities::of(self)
    }
}

#[cfg(test)]
mod tests {
    use super::{Capabilities, Capability};

    #[test]
    fn a_capability_in_the_second_word_is_set_and_read_alone() {
        let late = Capability::EmblemStatics;
        assert!(late as u32 >= u64::BITS);
        let set = Capabilities::of(late);
        assert!(set.contains(late));
        assert!(!set.contains(Capability::EnteredThisTurn));
        assert!(!Capabilities::of(Capability::EnteredThisTurn).contains(late));
        let both = set | Capabilities::of(Capability::DefinesColor);
        assert!(both.contains(late) && both.contains(Capability::DefinesColor));
        assert!(both.intersects(set) && both.contains_all(set) && !set.contains_all(both));
        assert!(!Capabilities::NONE.intersects(both));
    }
}
