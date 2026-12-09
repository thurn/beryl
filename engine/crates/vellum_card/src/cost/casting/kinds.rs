//! Which keyword costs were paid for a spell ([`CastingKinds`]), as its cast triggers and the
//! permanent it becomes remember them.

use std::hash::{Hash, Hasher};

#[cfg(doc)]
use super::CastingOption;

/// Which keyword a [`CastingOption`] is, as an effect asks whether its cost was paid
/// ([`crate::Condition::Paid`]). New kinds go after the last one: a kind's place in this list
/// is its bit in [`CastingKinds::bits`], which a memo store indexes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CastingKind {
    Kicker,
    /// The second kicker cost of a face with two distinct kicker costs
    /// ("Kicker [cost1] and/or [cost2]", [CR 702.33a](https://yawgatog.com/resources/magic-rules/#R70233a)).
    SecondKicker,
    Offspring,
    Impending,
    Overload,
    Evoke,
    Alternative,
    /// Escape, as "it escaped" asks ([CR 702.138b]): "A spell or permanent 'escaped' if that
    /// spell or the spell that became that permanent as it resolved was cast from a graveyard
    /// with an escape ability."
    ///
    /// [CR 702.138b]: https://yawgatog.com/resources/magic-rules/#R702138b
    Escape,
    Mutate,
    Dash,
    Warp,
    Miracle,
    /// A printed flashback cost ([`CastingOption::Flashback`]).
    Flashback,
    Replicate,
    /// Madness, as "its madness cost was paid" asks. No casting option has this kind yet.
    Madness,
    /// Blitz, as "its blitz cost was paid" asks. No casting option has this kind yet.
    Blitz,
    /// Foretell, as "it was foretold" asks. No casting option has this kind yet.
    Foretell,
    /// Bargain, an additional cost, as "it was bargained" asks. No casting option has this
    /// kind yet.
    Bargain,
    /// Gift, an additional cost, as "the gift was promised" asks. No casting option has this
    /// kind yet.
    Gift,
}

impl CastingKind {
    /// Every kind, in the order of the list.
    pub const ALL: [CastingKind; 19] = [
        CastingKind::Kicker,
        CastingKind::SecondKicker,
        CastingKind::Offspring,
        CastingKind::Impending,
        CastingKind::Overload,
        CastingKind::Evoke,
        CastingKind::Alternative,
        CastingKind::Escape,
        CastingKind::Mutate,
        CastingKind::Dash,
        CastingKind::Warp,
        CastingKind::Miracle,
        CastingKind::Flashback,
        CastingKind::Replicate,
        CastingKind::Madness,
        CastingKind::Blitz,
        CastingKind::Foretell,
        CastingKind::Bargain,
        CastingKind::Gift,
    ];

    /// This kind's position in the list of remembered casting costs.
    pub const fn index(self) -> u8 {
        self as u8
    }
}

/// Where a [`CastingKind`] is kept in [`CastingKinds`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    /// An additional cost, a bit of the first byte.
    Additional(u8),
    /// The one alternative cost, a code from 1 in bits 3 to 6 of the first byte.
    Alternative(u8),
    /// An additional cost, a bit of the second byte.
    Extra(u8),
}

/// Where each kind is kept. The first byte is the one a cast trigger's controller stores
/// (`vellum_kernel`'s `AbilityController`), so its kinds and codes never move.
const fn encoding(kind: CastingKind) -> Encoding {
    match kind {
        CastingKind::Kicker => Encoding::Additional(0),
        CastingKind::SecondKicker => Encoding::Additional(1),
        CastingKind::Offspring => Encoding::Additional(2),
        CastingKind::Replicate => Encoding::Additional(7),
        CastingKind::Impending => Encoding::Alternative(1),
        CastingKind::Overload => Encoding::Alternative(2),
        CastingKind::Evoke => Encoding::Alternative(3),
        CastingKind::Alternative => Encoding::Alternative(4),
        CastingKind::Escape => Encoding::Alternative(5),
        CastingKind::Mutate => Encoding::Alternative(6),
        CastingKind::Dash => Encoding::Alternative(7),
        CastingKind::Warp => Encoding::Alternative(8),
        CastingKind::Miracle => Encoding::Alternative(9),
        CastingKind::Flashback => Encoding::Alternative(10),
        CastingKind::Madness => Encoding::Alternative(11),
        CastingKind::Blitz => Encoding::Alternative(12),
        CastingKind::Foretell => Encoding::Alternative(13),
        CastingKind::Bargain => Encoding::Extra(0),
        CastingKind::Gift => Encoding::Extra(1),
    }
}

/// The kind whose alternative code is the index, found from [`encoding`] at compile time.
const BY_CODE: [Option<CastingKind>; 16] = {
    let mut by_code = [None; 16];
    let mut i = 0;
    while i < CastingKind::ALL.len() {
        if let Encoding::Alternative(code) = encoding(CastingKind::ALL[i]) {
            assert!(code >= 1 && code < 16 && by_code[code as usize].is_none());
            by_code[code as usize] = Some(CastingKind::ALL[i]);
        }
        i += 1;
    }
    by_code
};

/// The largest alternative code a kind has.
const LARGEST_CODE: u8 = {
    let mut largest = 0;
    let mut code: u8 = 0;
    while code < 16 {
        if BY_CODE[code as usize].is_some() {
            largest = code;
        }
        code += 1;
    }
    largest
};

/// The kinds of cost paid for one spell, as its cast triggers and the permanent it becomes
/// remember them. In the first byte, bits 0 to 2 are kicker, the second kicker and
/// offspring, bit 7 is replicate, and bits 3 to 6 hold the code of the one alternative cost
/// paid, if any (see CR 118.9a): "Only one alternative cost can be applied to any one spell
/// as it's being cast." The second byte has a bit for each later additional cost: bargain
/// and gift. Alternative code 15 is never used: with the additional bits set, it would reach
/// the code `vellum_kernel`'s `AbilityController` keeps for a transformed source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CastingKinds([u8; 2]);

const _: () = assert!(size_of::<CastingKinds>() == 2 && align_of::<CastingKinds>() == 1);
const _: () = assert!(LARGEST_CODE < 15);

/// The first byte as the one-byte store hashed it, and the second only when it has a kind,
/// so that every spell cast without bargain or gift hashes as it did before.
impl Hash for CastingKinds {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0[0].hash(h);
        if self.0[1] != 0 {
            self.0[1].hash(h);
        }
    }
}

impl CastingKinds {
    pub const NONE: CastingKinds = CastingKinds([0; 2]);

    const REPLICATE: u8 = 1 << 7;
    const ADDITIONAL_MASK: u8 = Self::REPLICATE | 0b111;
    const ALTERNATIVE_SHIFT: u8 = 3;

    /// The largest value of [`CastingKinds::packed`] without replicate: every additional
    /// kind of the first byte and the largest alternative code.
    pub const MOST_PACKED_WITHOUT_REPLICATE: u8 = (LARGEST_CODE << Self::ALTERNATIVE_SHIFT) | 0b111;

    /// Records an additional cost or the single alternative cost.
    #[inline]
    #[must_use]
    pub const fn with(self, kind: CastingKind) -> CastingKinds {
        let [low, high] = self.0;
        match encoding(kind) {
            Encoding::Additional(bit) => CastingKinds([low | (1 << bit), high]),
            Encoding::Alternative(code) => {
                debug_assert!(self.alternative() == 0 || self.alternative() == code);
                let low = (low & Self::ADDITIONAL_MASK) | (code << Self::ALTERNATIVE_SHIFT);
                CastingKinds([low, high])
            }
            Encoding::Extra(bit) => CastingKinds([low, high | (1 << bit)]),
        }
    }

    #[inline]
    pub const fn contains(self, kind: CastingKind) -> bool {
        match encoding(kind) {
            Encoding::Additional(bit) => self.0[0] & (1 << bit) != 0,
            Encoding::Alternative(code) => self.alternative() == code,
            Encoding::Extra(bit) => self.0[1] & (1 << bit) != 0,
        }
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0[0] == 0 && self.0[1] == 0
    }

    /// Whether a kind of the second byte is among them: bargain or gift.
    #[inline]
    pub const fn has_second_byte(self) -> bool {
        self.0[1] != 0
    }

    /// The kinds other than replicate, for a cast trigger that records it separately.
    #[must_use]
    pub const fn without_replicate(self) -> CastingKinds {
        CastingKinds([self.0[0] & !Self::REPLICATE, self.0[1]])
    }

    /// The compact value used to store these kinds with a cast trigger: the first byte only.
    /// A cast trigger that asks about bargain or gift reads the spell's casting options while
    /// the spell is on the stack.
    pub const fn packed(self) -> u8 {
        self.0[0]
    }

    /// Restores a value produced by [`CastingKinds::packed`].
    pub const fn from_packed(packed: u8) -> CastingKinds {
        let kinds = CastingKinds([packed, 0]);
        assert!(kinds.alternative() <= LARGEST_CODE);
        kinds
    }

    const fn alternative(self) -> u8 {
        (self.0[0] & !Self::ADDITIONAL_MASK) >> Self::ALTERNATIVE_SHIFT
    }

    /// A bit for each kind at its place in the list ([`CastingKind::index`]), as a memo store
    /// indexes it.
    #[inline]
    pub const fn bits(self) -> u32 {
        let [low, high] = self.0;
        let mut bits = (low & 0b111) as u32;
        if low & Self::REPLICATE != 0 {
            bits |= 1 << CastingKind::Replicate.index();
        }
        if let Some(kind) = BY_CODE[self.alternative() as usize] {
            bits |= 1 << kind.index();
        }
        if high != 0 {
            bits |= Self::extra_bits(high);
        }
        bits
    }

    /// The bits of [`CastingKinds::bits`] of the kinds in the second byte.
    #[cold]
    const fn extra_bits(high: u8) -> u32 {
        let mut bits = 0;
        let mut i = 0;
        while i < CastingKind::ALL.len() {
            let kind = CastingKind::ALL[i];
            if let Encoding::Extra(bit) = encoding(kind)
                && high & (1 << bit) != 0
            {
                bits |= 1 << kind.index();
            }
            i += 1;
        }
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALTERNATIVES: [CastingKind; 13] = [
        CastingKind::Impending,
        CastingKind::Overload,
        CastingKind::Evoke,
        CastingKind::Alternative,
        CastingKind::Escape,
        CastingKind::Mutate,
        CastingKind::Dash,
        CastingKind::Warp,
        CastingKind::Miracle,
        CastingKind::Flashback,
        CastingKind::Madness,
        CastingKind::Blitz,
        CastingKind::Foretell,
    ];

    #[test]
    fn casting_kinds_packs_all_additional_and_alternative_kinds_in_two_bytes() {
        assert_eq!(size_of::<CastingKinds>(), 2);
        for &alt in &ALTERNATIVES {
            let first = CastingKinds::NONE
                .with(CastingKind::Kicker)
                .with(CastingKind::SecondKicker)
                .with(CastingKind::Offspring)
                .with(alt);
            let roundtrip = CastingKinds::from_packed(first.packed());
            assert_eq!(roundtrip, first);
            let kinds = first
                .with(CastingKind::Replicate)
                .with(CastingKind::Bargain)
                .with(CastingKind::Gift);
            for kind in CastingKind::ALL {
                let alternative = ALTERNATIVES.contains(&kind);
                assert_eq!(
                    kinds.contains(kind),
                    !alternative || kind == alt,
                    "{kind:?}"
                );
                assert_eq!(roundtrip.contains(kind), kind == alt || kind.index() < 3);
            }
            let bits = kinds.bits();
            assert_eq!(bits & 0b111, 0b111);
            assert_eq!(bits & (1 << alt.index()), 1 << alt.index());
            assert_eq!(bits.count_ones(), 7);
            assert_eq!(kinds.without_replicate().packed(), first.packed());
        }
    }

    /// Codes 1 to 10 and the additional bits of the first byte keep the values the one-byte
    /// store gave them, which saved states and cast triggers hold.
    #[test]
    fn the_first_byte_keeps_its_old_encoding() {
        assert_eq!(CastingKinds::NONE.with(CastingKind::Kicker).packed(), 1);
        assert_eq!(CastingKinds::NONE.with(CastingKind::Offspring).packed(), 4);
        assert_eq!(
            CastingKinds::NONE.with(CastingKind::Replicate).packed(),
            128
        );
        assert_eq!(
            CastingKinds::NONE.with(CastingKind::Impending).packed(),
            1 << 3
        );
        assert_eq!(
            CastingKinds::NONE.with(CastingKind::Flashback).packed(),
            10 << 3
        );
        assert_eq!(
            CastingKinds::NONE.with(CastingKind::Foretell).packed(),
            13 << 3
        );
        assert_eq!(CastingKinds::NONE.with(CastingKind::Gift).packed(), 0);
    }

    /// The hash of kinds without bargain or gift is the hash of the old one-byte store.
    #[test]
    fn kinds_without_a_second_byte_hash_as_one_byte() {
        use std::collections::hash_map::DefaultHasher;
        let hash = |value: &dyn Fn(&mut DefaultHasher)| {
            let mut h = DefaultHasher::new();
            value(&mut h);
            h.finish()
        };
        let kicked = CastingKinds::NONE
            .with(CastingKind::Kicker)
            .with(CastingKind::Dash);
        assert_eq!(
            hash(&|h| kicked.hash(h)),
            hash(&|h| kicked.packed().hash(h))
        );
        let gift = kicked.with(CastingKind::Gift);
        assert_ne!(hash(&|h| gift.hash(h)), hash(&|h| kicked.hash(h)));
    }
}
