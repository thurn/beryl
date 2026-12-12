//! What a face makes as a mana source, found once per game for the mana solver, and the mana
//! of a face's basic land types.
//!
//! Implements: none. Classifies faces as mana sources for the mana solver; see CR 305.6 for
//! the basic land types' abilities.

use vellum_card::{BasicLandTypes, Face, Words};

use super::{has_dynamic_kinds, has_other_ability, is_planned, is_sacrificed, is_simple};

/// What a face makes as a source, found once per game ([`GameTable::facts`]) for the
/// many faces the mana solver reads: most implemented permanents are not sources, or sources whose
/// mana depends on nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManaFace {
    /// No mana ability the solver taps for: never a source.
    Not,
    /// Mana abilities the solver taps for, none limited to a kind of permanent you control:
    /// the kinds they make, how much each makes (the same for all), and whether the face has
    /// another ability.
    Plain { kinds: u8, amount: u8, other: bool },
    /// Anything else, which the solver reads from the face, and whether the face has another
    /// ability ([`has_other_ability`]), which reading it would find each time.
    Read { other: bool },
    /// A face with a priced mana ability ([`is_priced`]), which only the solver's path for
    /// mana abilities with a price plans (`vellum_rules`' `mana::rich`): the plain path leaves
    /// it after one test.
    Priced,
}

impl ManaFace {
    /// Whether the face has an ability other than those the solver taps for
    /// ([`has_other_ability`]), when this says: `None` for a face that is no source, and for
    /// a priced one, which the plain path does not read.
    #[inline]
    pub fn other(self) -> Option<bool> {
        match self {
            ManaFace::Plain { other, .. } | ManaFace::Read { other } => Some(other),
            ManaFace::Not | ManaFace::Priced => None,
        }
    }
}

impl ManaFace {
    /// What `face` makes as a source, with its basic land types' mana ([`land_mana`]).
    pub fn of(face: &Face) -> ManaFace {
        if face.abilities.iter().any(is_planned) {
            return ManaFace::Priced;
        }
        let intrinsic = land_mana(face, &Words::NONE);
        let simple = || face.abilities.iter().filter(|a| is_simple(a));
        if intrinsic == 0
            && !face
                .abilities
                .iter()
                .any(|a| is_simple(a) || is_sacrificed(a))
        {
            return ManaFace::Not;
        }
        let other = has_other_ability(face);
        if (intrinsic == 0 && simple().next().is_none())
            || simple().any(|a| a.only_if_you_control().is_some() || has_dynamic_kinds(a))
        {
            return ManaFace::Read { other };
        }
        let kinds = simple().fold(intrinsic, |k, a| k | a.produces().colors);
        let amount = simple()
            .next_back()
            .map_or(u8::from(intrinsic != 0), |a| a.produces().amount);
        // A face whose plain abilities make different amounts, such as "{T}: Add {U}" beside
        // "{T}: Add {U}{U}", is no single amount: it is read ability by ability.
        if kinds == 0
            || (intrinsic != 0 && amount != 1)
            || simple().any(|a| a.produces().amount != amount)
        {
            return ManaFace::Read { other };
        }
        ManaFace::Plain {
            kinds,
            amount,
            other,
        }
    }
}

/// The mana of the intrinsic abilities of `face`'s basic land types (see [CR 305.6]), a bit per
/// color, less what it writes out as Plains does, read through `words`: "Island" makes {U}.
///
/// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
#[inline]
pub fn land_mana(face: &Face, words: &Words) -> u8 {
    if !face.types.intersects(vellum_card::Types::LAND) {
        return 0;
    }
    let written = face
        .abilities
        .iter()
        .filter(|a| is_simple(a) && a.produces().amount == 1)
        .fold(0, |k, a| k | a.produces().colors);
    if words.changes_subtypes() {
        return crate::effects::text::changed_land_mana(face, words, written);
    }
    let printed = BasicLandTypes::of(face.subtypes.read(&Words::NONE));
    printed.mana().intrinsic_mana() & !written
}
