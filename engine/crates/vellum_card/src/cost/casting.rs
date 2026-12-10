//! The ways a spell may be cast besides paying its mana cost: alternative and additional
//! costs, and which of them a cast paid.

use crate::definition::Face;
use crate::index::CastingIx;

mod kinds;
mod option;

pub use kinds::{CastingKind, CastingKinds};
pub use option::{
    BARGAIN_PARTS, CASUALTY_PARTS, CastingOption, ESCAPE_EXILES, OptionKind, OptionTrigger,
    RETRACE_PARTS,
};

/// A set of a face's casting options ([`Face::casting`]): those chosen for one cast, as its
/// decision option and stack entry record them. A bit for each option the face lists, at
/// most [`Castings::MOST`], [`Castings::FREE`] for a cast without paying its mana cost that a
/// rule change gives, and [`Castings::ESCAPE`] for a cast with the escape an effect grants
/// the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Castings(u8);

// The face's options, the free cast and the granted escape each have their own bits.
const _: () = assert!(
    Castings::FREE.0 == 1 << Castings::MOST
        && Castings::ESCAPE.0 == 1 << (Castings::MOST + 1)
        && Castings::MOST + 2 == u8::BITS as usize
);

impl Castings {
    pub const NONE: Castings = Castings(0);
    /// The fuse option of the combined spell characteristics.
    pub const FUSE: Castings = Castings::only(0);

    /// The most options a face lists: the last two bits are [`Castings::FREE`] and
    /// [`Castings::ESCAPE`].
    pub const MOST: usize = 6;

    /// Cast without paying its mana cost, the alternative cost a rule change in force gives
    /// ([`crate::Governed::AlternativeCost`]), as Omniscience's "You may cast spells from your
    /// hand without paying their mana costs." It lists no option of the face, and no
    /// alternative cost of the face is paid with it (see CR 118.9a).
    pub const FREE: Castings = Castings(1 << Castings::MOST);

    /// Cast with the escape an effect grants the card ([`CastingOption::Escape`]), its cost
    /// the card's mana cost and [`ESCAPE_EXILES`].
    pub const ESCAPE: Castings = Castings(1 << (Castings::MOST + 1));

    /// Cast with the retrace an effect grants the card, as Six's "nonland permanent cards in
    /// your graveyard have retrace" and Wrenn and Six's emblem grant it: from a graveyard, for
    /// its mana cost, with [`crate::cost::RETRACE_PARTS`] as an additional cost
    /// ([CR 702.81a](https://yawgatog.com/resources/magic-rules/#R70281a)): "'Retrace' means
    /// 'You may cast this card from your graveyard by discarding a land card as an additional
    /// cost to cast it.'" [`Castings::FREE`] and [`Castings::ESCAPE`] are both alternative
    /// costs, so no cast has both of their bits, and this is the value with both set.
    pub const GRANTED_RETRACE: Castings = Castings(Castings::FREE.0 | Castings::ESCAPE.0);

    /// The option at index `i` in [`Face::casting`] alone, counting from 0, as a scenario
    /// writes it.
    pub const fn only(i: u8) -> Castings {
        assert!((i as usize) < Castings::MOST, "six options at most");
        Castings(1 << i)
    }

    /// The same options, with the option at index `i` in [`Face::casting`] too, counting from 0.
    #[must_use]
    pub const fn with(self, i: u8) -> Castings {
        assert!((i as usize) < Castings::MOST, "six options at most");
        Castings(self.0 | (1 << i))
    }

    /// Every set of `face`'s options, the empty one first.
    pub fn subsets(face: &Face) -> impl Iterator<Item = Castings> {
        let n = face.casting.len();
        debug_assert!(n <= Castings::MOST);
        (0..(1u16 << n)).map(|m| Castings(u8::try_from(m).expect("six options at most")))
    }

    /// The same options, with the granted escape too.
    #[must_use]
    pub const fn with_escape(self) -> Castings {
        Castings(self.0 | Castings::ESCAPE.0)
    }

    /// The same options, with the granted retrace too ([`Castings::GRANTED_RETRACE`]).
    #[must_use]
    pub const fn with_retrace(self) -> Castings {
        Castings(self.0 | Castings::GRANTED_RETRACE.0)
    }

    /// The same options, cast without paying the mana cost under a rule ([`Castings::FREE`]).
    #[must_use]
    pub const fn with_free(self) -> Castings {
        Castings(self.0 | Castings::FREE.0)
    }

    /// Whether it is a cast without paying the mana cost under a rule ([`Castings::FREE`]),
    /// and not [`Castings::GRANTED_RETRACE`], which sets that bit too.
    pub const fn is_free(self) -> bool {
        self.0 & Castings::GRANTED_RETRACE.0 == Castings::FREE.0
    }

    /// Whether it is a cast with the escape an effect grants ([`Castings::ESCAPE`]), and not
    /// [`Castings::GRANTED_RETRACE`], which sets that bit too.
    pub const fn escapes(self) -> bool {
        self.0 & Castings::GRANTED_RETRACE.0 == Castings::ESCAPE.0
    }

    /// Whether it is a cast with the retrace an effect grants ([`Castings::GRANTED_RETRACE`]).
    pub const fn retraces(self) -> bool {
        self.0 & Castings::GRANTED_RETRACE.0 == Castings::GRANTED_RETRACE.0
    }

    /// Whether it pays either a printed or a granted escape cost.
    pub fn pays_escape(self, face: &Face) -> bool {
        self.escapes()
            || (!self.is_empty()
                && self
                    .paid(face)
                    .any(|option| matches!(option, CastingOption::Escape { .. })))
    }

    /// Whether it pays a flashback cost printed on `face` ([`CastingOption::Flashback`]).
    pub fn pays_printed_flashback(self, face: &Face) -> bool {
        !self.is_empty()
            && self
                .paid(face)
                .any(|option| matches!(option, CastingOption::Flashback { .. }))
    }

    /// Whether it has the option at `option` in [`Face::casting`].
    pub fn contains(self, option: CastingIx) -> bool {
        usize::from(option.get()) < Castings::MOST && self.0 & (1 << option.get()) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The set as a bitmask over [`Face::casting`], the form scenario files are exported in.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// The indices in [`Face::casting`] of its options, in order: not the granted escape or
    /// the free cast, which the face doesn't list.
    pub fn indices(self) -> impl Iterator<Item = CastingIx> {
        (0..u8::try_from(Castings::MOST).expect("the option count fits in a byte"))
            .filter(move |&i| self.0 & (1 << i) != 0)
            .map(CastingIx::new)
    }

    /// The options of `face` it has, in the face's order, and then the granted escape, its
    /// cost the face's mana cost ([`CastingOption::Escape`]), or the granted retrace, an
    /// additional cost ([`CastingOption::Retrace`]).
    pub fn paid(self, face: &Face) -> impl Iterator<Item = CastingOption> + '_ {
        let granted = match self.0 & Castings::GRANTED_RETRACE.0 {
            0 => None,
            bits if bits == Castings::ESCAPE.0 => Some(CastingOption::Escape {
                cost: face.cost,
                parts: &ESCAPE_EXILES,
            }),
            bits if bits == Castings::GRANTED_RETRACE.0 => Some(CastingOption::Retrace),
            _ => None,
        };
        face.casting
            .iter()
            .enumerate()
            .filter(move |&(i, _)| i < Castings::MOST && self.0 & (1 << i) != 0)
            .map(|(_, &o)| o)
            .chain(granted)
    }

    /// The kinds of cost paid for `face`, mapping the first [`CastingOption::Kicker`] to
    /// [`CastingKind::Kicker`], the second to [`CastingKind::SecondKicker`], and every other
    /// option via [`CastingOption::kind`].
    pub fn kinds(self, face: &Face) -> CastingKinds {
        let mut kinds = CastingKinds::NONE;
        let mut kickers = 0u8;
        for (i, &option) in face.casting.iter().enumerate() {
            let is_kicker = matches!(option, CastingOption::Kicker { .. });
            if i < Castings::MOST && self.0 & (1 << i) != 0 {
                let kind = if is_kicker {
                    Some(if kickers == 0 {
                        CastingKind::Kicker
                    } else {
                        CastingKind::SecondKicker
                    })
                } else {
                    option.kind()
                };
                if let Some(kind) = kind {
                    kinds = kinds.with(kind);
                }
            }
            if is_kicker {
                kickers += 1;
            }
        }
        if self.escapes() {
            kinds = kinds.with(CastingKind::Escape);
        }
        kinds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mana;

    #[test]
    fn castings_kinds_distinguishes_first_and_second_kicker() {
        static DUAL: Face = Face::EMPTY.casting(&[
            CastingOption::Kicker {
                cost: mana("{G}"),
                min_x: 0,
            },
            CastingOption::Kicker {
                cost: mana("{1}{U}"),
                min_x: 0,
            },
        ]);
        assert_eq!(Castings::NONE.kinds(&DUAL), CastingKinds::NONE);
        assert_eq!(
            Castings::only(0).kinds(&DUAL),
            CastingKinds::NONE.with(CastingKind::Kicker)
        );
        assert_eq!(
            Castings::only(1).kinds(&DUAL),
            CastingKinds::NONE.with(CastingKind::SecondKicker)
        );
        assert_eq!(
            Castings::only(0).with(1).kinds(&DUAL),
            CastingKinds::NONE
                .with(CastingKind::Kicker)
                .with(CastingKind::SecondKicker)
        );
    }
}
