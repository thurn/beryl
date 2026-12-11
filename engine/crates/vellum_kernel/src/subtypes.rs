//! The subtypes of a game, numbered by its table, and the set of them a permanent has.
//!
//! Implements: CR 205.3c, CR 205.3e, CR 205.3m, CR 702.73a
//!
//! see [CR 205.3](https://yawgatog.com/resources/magic-rules/#R2053): the catalogs list over 500
//! subtypes (`vellum_card::Subtype`), too many for a bit each in every permanent's layer
//! results. A game can only ever meet the few its cards print, ask about or give, so the
//! [`crate::GameTable`] numbers those ([`SubtypeNumbers`]), as it numbers the game's cards,
//! and the state keeps a 128-bit [`GameSubtypes`] by those numbers. A game whose cards name
//! more than [`GAME_SUBTYPES`] fails to make a table
//! ([`crate::table::TableError::Subtypes`]).
//!
//! One bit stands for every creature type: what a changeling has
//! ([CR 702.73a](https://yawgatog.com/resources/magic-rules/#R70273a)): "Changeling is a
//! characteristic-defining ability. “Changeling” means “This object is every creature
//! type.”" A set with it contains every creature type, numbered by the game or not, and a
//! face that prints every creature type gets it in place of a number for each.
//!
//! An effect that lets a player choose a creature type
//! ([CR 205.3e](https://yawgatog.com/resources/magic-rules/#R2053e): "If an effect instructs
//! a player to choose a subtype, that player must choose one, and only one, existing
//! subtype") can choose one no card of the game names. Every such type has the same
//! consequences in the game, since nothing of it reads one, so the choice is among the
//! creature types the game numbers and one more for all the rest
//! ([`SubtypeNumbers::creature_types`]): the set stays 128 bits.

use vellum_card::{CardDef, Subtype, Subtypes, Types, Words};

/// The subtypes a game numbers at most: a bit of [`GameSubtypes`] each, and one more for
/// every creature type.
pub const GAME_SUBTYPES: usize = 127;

/// The bit of every creature type.
const EVERY_CREATURE_TYPE: usize = 127;

/// No number: a subtype the game's cards never name.
const UNNUMBERED: u8 = u8::MAX;

/// The card types whose subtypes are the creature types (CR 205.3m).
const CREATURE_TYPES: Types = Types::CREATURE.union(Types::KINDRED);

/// Every creature type, found as the crate compiles.
const EVERY: Subtypes = Subtypes::every(CREATURE_TYPES);

/// The numbers a game gives the subtypes its cards name.
#[derive(Clone, Debug)]
pub struct SubtypeNumbers {
    /// Per [`Subtype`], its number, or [`UNNUMBERED`].
    numbers: Vec<u8>,
    /// Per [`Subtype`], the test of whether a set has it, found once per game: the filters
    /// that ask for a subtype run in the scans over every permanent.
    tests: Vec<HasSubtype>,
    /// Per number, its subtype.
    subtypes: Vec<Subtype>,
    /// Each card type's subtypes, including the every-creature-type bit where applicable.
    by_type: [GameSubtypes; u16::BITS as usize],
    /// The subtypes some card of the game can give an object other than by printing them
    /// (`CardDef::given_subtypes`).
    given: GameSubtypes,
}

impl SubtypeNumbers {
    /// Numbers every subtype `defs` print, ask about or give (`CardDef::subtypes`), in
    /// [`Subtype`]'s order, so the same cards always number them alike. A face printing
    /// every creature type takes the bit of every creature type for them.
    ///
    /// # Errors
    ///
    /// How many there are, when that is more than [`GAME_SUBTYPES`].
    pub fn new(defs: &[&CardDef]) -> Result<Self, usize> {
        let mut named = Subtypes::NONE;
        let mut given = Subtypes::NONE;
        for def in defs {
            def.given_subtypes(&mut |subtypes| given = given.union(subtypes));
            def.subtypes(&mut |subtypes| {
                let subtypes = if subtypes.contains_all(EVERY) {
                    subtypes.minus(EVERY)
                } else {
                    subtypes
                };
                named = named.union(subtypes);
            });
        }
        let subtypes: Vec<Subtype> = named.iter().collect();
        if subtypes.len() > GAME_SUBTYPES {
            return Err(subtypes.len());
        }
        let mut numbers = vec![UNNUMBERED; Subtype::ALL.len()];
        let mut by_type = [GameSubtypes::NONE; u16::BITS as usize];
        for &(ty, _) in Types::NAMED {
            let index = ty.0.trailing_zeros() as usize;
            if ty.intersects(CREATURE_TYPES) {
                by_type[index] = by_type[index].with_bit(EVERY_CREATURE_TYPE);
            }
        }
        for (n, &subtype) in subtypes.iter().enumerate() {
            numbers[subtype.index()] = u8::try_from(n).expect("at most 127 numbers");
            for &(ty, _) in Types::NAMED {
                if ty.intersects(subtype.card_type()) {
                    let index = ty.0.trailing_zeros() as usize;
                    by_type[index] = by_type[index].with_bit(n);
                }
            }
        }
        let tests = Subtype::ALL
            .iter()
            .map(|&subtype| {
                let mask = GameSubtypes::NONE;
                let mask = match numbers[subtype.index()] {
                    UNNUMBERED => mask,
                    n => mask.with_bit(usize::from(n)),
                };
                HasSubtype(if subtype.card_type().intersects(CREATURE_TYPES) {
                    mask.with_bit(EVERY_CREATURE_TYPE)
                } else {
                    mask
                })
            })
            .collect();
        let mut numbered = Self {
            numbers,
            tests,
            subtypes,
            by_type,
            given: GameSubtypes::NONE,
        };
        numbered.given = numbered.of(given);
        Ok(numbered)
    }

    /// The subtypes some card of the game can give an object other than by printing them: by
    /// a continuous effect or a copy exception. An object whose printed face lacks a subtype
    /// outside this set never has that subtype.
    #[inline]
    pub fn given(&self) -> GameSubtypes {
        self.given
    }

    /// The number of `subtype` in the game, if its cards name it.
    #[inline]
    fn number(&self, subtype: Subtype) -> Option<usize> {
        let n = self.numbers[subtype.index()];
        (n != UNNUMBERED).then_some(usize::from(n))
    }

    /// The subtype numbered `n`, if the game numbers one so.
    #[inline]
    pub fn subtype(&self, n: u8) -> Option<Subtype> {
        self.subtypes.get(usize::from(n)).copied()
    }

    /// The creature types the game numbers, each with its number, in number order
    /// ([CR 205.3m](https://yawgatog.com/resources/magic-rules/#R2053m)): "Creatures and
    /// kindreds share their lists of subtypes; these subtypes are called creature types."
    pub fn creature_types(&self) -> impl Iterator<Item = (u8, Subtype)> + '_ {
        (0u8..)
            .zip(&self.subtypes)
            .filter(|(_, subtype)| subtype.card_type().intersects(CREATURE_TYPES))
            .map(|(n, &subtype)| (n, subtype))
    }

    /// The printed subtypes of the first two faces of each of `defs`, by these numbers: their
    /// type lines as printed ([`Words::NONE`]), the base an object without text changes
    /// starts from.
    pub fn of_cards(&self, defs: &[&CardDef]) -> Vec<[GameSubtypes; 2]> {
        defs.iter()
            .map(|d| {
                let of = |i: usize| {
                    d.faces.get(i).map_or(GameSubtypes::NONE, |f| {
                        self.of(f.subtypes.read(&Words::NONE))
                    })
                };
                [of(0), of(1)]
            })
            .collect()
    }

    /// The test of whether a set has `subtype`: one AND, to ask of many sets.
    #[inline]
    pub fn has(&self, subtype: Subtype) -> HasSubtype {
        self.tests[subtype.index()]
    }

    /// A face's printed subtypes by the game's numbers. Every one is numbered, but those of
    /// a face printing every creature type, which take the one bit.
    pub fn of(&self, subtypes: Subtypes) -> GameSubtypes {
        let mut set = GameSubtypes::NONE;
        let subtypes = if subtypes.contains_all(EVERY) {
            set = set.with_bit(EVERY_CREATURE_TYPE);
            subtypes.minus(EVERY)
        } else {
            subtypes
        };
        for subtype in subtypes.iter() {
            if let Some(n) = self.number(subtype) {
                set = set.with_bit(n);
            }
        }
        set
    }
}

/// A set of subtypes by a game's numbers ([`SubtypeNumbers`]), with a bit for every creature
/// type (CR 702.73a). Its members are read through the game's table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GameSubtypes([u64; 2]);

impl GameSubtypes {
    pub const NONE: GameSubtypes = GameSubtypes([0; 2]);

    #[inline]
    fn has_bit(self, bit: usize) -> bool {
        self.0[bit >> 6] & (1 << (bit & 63)) != 0
    }

    #[inline]
    fn with_bit(mut self, bit: usize) -> GameSubtypes {
        self.0[bit >> 6] |= 1 << (bit & 63);
        self
    }

    /// Whether the set has `subtype`, numbered by `numbers`. A subtype the game's cards never
    /// name is in no set, but a creature type in one with every creature type.
    #[inline]
    pub fn contains(self, numbers: &SubtypeNumbers, subtype: Subtype) -> bool {
        numbers.has(subtype).of(self)
    }

    /// Whether the set has the creature type the game numbered `n`, or every creature type.
    /// [`crate::chosen::ANOTHER`], a creature type no card of the game names, is in a set
    /// only with every creature type.
    #[inline]
    pub fn has_creature_type(self, n: u8) -> bool {
        self.has_bit(EVERY_CREATURE_TYPE)
            || (usize::from(n) < EVERY_CREATURE_TYPE && self.has_bit(usize::from(n)))
    }

    /// The subtypes present in either set.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self([self.0[0] | other.0[0], self.0[1] | other.0[1]])
    }

    /// The set with `subtype` added.
    ///
    /// # Panics
    ///
    /// In a debug build, when the game's cards never name `subtype`: `CardDef::subtypes`
    /// finds every subtype a definition's data gives, so only a Rust body could.
    #[inline]
    #[must_use]
    pub fn with(self, numbers: &SubtypeNumbers, subtype: Subtype) -> GameSubtypes {
        let Some(n) = numbers.number(subtype) else {
            debug_assert!(false, "no card of the game names the subtype {subtype:?}");
            return self;
        };
        self.with_bit(n)
    }

    /// The set with every creature type added (see
    /// [CR 702.73a](https://yawgatog.com/resources/magic-rules/#R70273a)): “Changeling”
    /// means “This object is every creature type.”
    #[inline]
    #[must_use]
    pub fn with_every_creature_type(self) -> GameSubtypes {
        self.with_bit(EVERY_CREATURE_TYPE)
    }

    /// The members correlated with one of `types`, the card types they belong to
    /// ([CR 205.3c](https://yawgatog.com/resources/magic-rules/#R2053c)).
    #[must_use]
    pub fn of_types(self, numbers: &SubtypeNumbers, types: Types) -> GameSubtypes {
        let mut mask = GameSubtypes::NONE;
        let mut remaining = types.0;
        while remaining != 0 {
            mask = mask.union(numbers.by_type[remaining.trailing_zeros() as usize]);
            remaining &= remaining - 1;
        }
        GameSubtypes([self.0[0] & mask.0[0], self.0[1] & mask.0[1]])
    }

    /// The members correlated with none of `types`
    /// ([CR 205.3c](https://yawgatog.com/resources/magic-rules/#R2053c)): what is left when
    /// an effect sets a subtype of those card types.
    #[must_use]
    pub fn without_types(self, numbers: &SubtypeNumbers, types: Types) -> GameSubtypes {
        let of = self.of_types(numbers, types);
        GameSubtypes([self.0[0] & !of.0[0], self.0[1] & !of.0[1]])
    }

    /// The numbered members, in [`Subtype`]'s order; with every creature type, those the
    /// game numbers.
    pub fn iter(self, numbers: &SubtypeNumbers) -> impl Iterator<Item = Subtype> + '_ {
        numbers
            .subtypes
            .iter()
            .copied()
            .filter(move |&subtype| self.contains(numbers, subtype))
    }
}

/// Whether a set has one subtype ([`SubtypeNumbers::has`]): the subtype's bit, and the bit of
/// every creature type for a creature type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HasSubtype(GameSubtypes);

impl HasSubtype {
    /// Whether any set of the game can have the subtype: whether its cards name it, or it is
    /// a creature type.
    #[inline]
    pub fn possible(self) -> bool {
        self.0 != GameSubtypes::NONE
    }

    /// Whether `set` has the subtype.
    #[inline]
    pub fn of(self, set: GameSubtypes) -> bool {
        (set.0[0] & self.0.0[0]) | (set.0[1] & self.0.0[1]) != 0
    }
}

#[cfg(test)]
mod tests {
    use vellum_card::{CardDef, Face, Subtype, Subtypes, Types, card};

    use super::{GAME_SUBTYPES, GameSubtypes, SubtypeNumbers};

    static KNIGHT: CardDef = card(
        "Knight",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .subtypes(Subtypes::of(&[Subtype::Human, Subtype::Knight]))],
    );
    static SHAPESHIFTER: CardDef = card(
        "Shapeshifter",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .subtypes(Subtypes::every(Types::CREATURE))],
    );
    static LAND: CardDef = card(
        "Land",
        &[Face::EMPTY
            .types(Types::LAND)
            .subtypes(Subtypes::of(&[Subtype::Island]))],
    );

    /// A game numbers what its cards print, in order, and no other subtype is in a set.
    #[test]
    fn a_game_numbers_its_subtypes() {
        let numbers = SubtypeNumbers::new(&[&LAND, &KNIGHT]).unwrap();
        let knight = numbers.of(KNIGHT.faces[0].subtypes.read(&vellum_card::Words::NONE));
        assert!(knight.contains(&numbers, Subtype::Knight));
        assert!(!knight.contains(&numbers, Subtype::Island));
        assert!(!knight.contains(&numbers, Subtype::Elf));
        assert_eq!(
            knight.iter(&numbers).collect::<Vec<_>>(),
            vec![Subtype::Human, Subtype::Knight]
        );
        let land = numbers
            .of(LAND.faces[0].subtypes.read(&vellum_card::Words::NONE))
            .with(&numbers, Subtype::Knight);
        assert_eq!(
            land.iter(&numbers).collect::<Vec<_>>(),
            vec![Subtype::Island, Subtype::Knight]
        );
        assert!(numbers.has(Subtype::Knight).of(land) && !numbers.has(Subtype::Human).of(land));
    }

    static FORESTS: CardDef = card(
        "Forests",
        &[Face::EMPTY
            .types(Types::LAND)
            .abilities(&[vellum_card::Ability::static_ability(
                &vellum_card::LayerSpec {
                    affected: vellum_card::prelude::permanents(vellum_card::prelude::land()),
                    condition: None,
                    modifications: &[vellum_card::Modification::AddSubtype(Subtype::Forest)],
                },
            )])],
    );

    /// The subtypes a game's cards give by an effect are apart from those they only print:
    /// no object of this game can become an Island or a Knight, and any land a Forest.
    #[test]
    fn a_game_knows_the_subtypes_its_effects_give() {
        let numbers = SubtypeNumbers::new(&[&LAND, &KNIGHT, &FORESTS]).unwrap();
        let given = numbers.given();
        assert!(numbers.has(Subtype::Forest).of(given));
        assert!(!numbers.has(Subtype::Island).of(given));
        assert!(!numbers.has(Subtype::Knight).of(given));
        let printed = SubtypeNumbers::new(&[&LAND, &KNIGHT]).unwrap();
        assert_eq!(printed.given(), GameSubtypes::NONE);
    }

    /// CR 702.73a: a changeling is every creature type, though the game numbers none, and
    /// keeps them while it is a creature (CR 205.3c).
    #[test]
    fn a_changeling_is_every_creature_type() {
        let numbers = SubtypeNumbers::new(&[&SHAPESHIFTER, &LAND]).unwrap();
        let every = numbers.of(SHAPESHIFTER.faces[0]
            .subtypes
            .read(&vellum_card::Words::NONE));
        assert!(every.contains(&numbers, Subtype::Elf));
        assert!(every.contains(&numbers, Subtype::TimeLord));
        assert!(!every.contains(&numbers, Subtype::Island));
        assert_eq!(every.of_types(&numbers, Types::LAND), GameSubtypes::NONE);
        assert_eq!(every.of_types(&numbers, Types::KINDRED), every);
    }

    /// A game whose cards name more subtypes than a set holds makes no numbers.
    #[test]
    fn too_many_subtypes() {
        let many: Vec<Subtype> = Subtype::ALL
            .iter()
            .copied()
            .filter(|s| s.card_type().contains(Types::CREATURE))
            .take(GAME_SUBTYPES + 1)
            .collect();
        let face = Face::EMPTY
            .types(Types::CREATURE)
            .subtypes(Subtypes::of(&many));
        let faces: &'static [Face] = Box::leak(Box::new([face]));
        let def: &'static CardDef = Box::leak(Box::new(card("Many", faces)));
        assert_eq!(SubtypeNumbers::new(&[def]).err(), Some(GAME_SUBTYPES + 1));
    }
}
