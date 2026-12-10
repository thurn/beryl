//! Mana: costs, the kinds of mana, and what a mana ability produces.

mod payment;
mod reduce;

pub use payment::{HybridCounts, SymbolCount};

use crate::continuous::RuleChange;
use crate::effect::Amount;
use crate::filter::Filter;

/// A mana cost: generic mana plus colored and colorless symbols, hybrid symbols, and any {X}.
///
/// A Phyrexian symbol, such as {B/P}, is held as an ordinary symbol of its color in
/// `symbols`, and [`ManaCost::phyrexian`] counts how many of the symbols of that color are
/// Phyrexian ([CR 107.4f]): "Phyrexian mana symbols are colored mana symbols ... A Phyrexian
/// mana symbol represents a cost that can be paid either with one mana of its color or by
/// paying 2 life."
/// So the mana value and the colors read `symbols` as they would of {B}.
///
/// [CR 107.4f]: https://yawgatog.com/resources/magic-rules/#R1074f
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ManaCost<N = u8, S: SymbolCount = u8> {
    pub generic: N,
    /// Symbols by [`ManaColor`] index: W, U, B, R, G, C. A Phyrexian symbol is one of its
    /// color's.
    pub symbols: [S; 6],
    /// How many {X} symbols it has
    /// ([CR 107.3a](https://yawgatog.com/resources/magic-rules/#R1073a)): their value is
    /// announced as the spell is cast or the ability activated.
    pub x: u8,
    /// Its two-color hybrid symbols, such as {W/B}, and how many of its symbols are
    /// Phyrexian.
    pub hybrid: S::Hybrid,
}

// A cost is held by value in a decision's prompt and in the payloads of a pending question,
// whose sizes are asserted.
const _: () = assert!(size_of::<ManaCost>() == 12);

impl ManaCost {
    pub const NONE: ManaCost = ManaCost {
        generic: 0,
        symbols: [0; 6],
        x: 0,
        hybrid: Hybrid::NONE,
    };

    /// Whether this printed cost has any mana symbols.
    pub const fn is_empty(self) -> bool {
        if self.generic != 0 || self.x != 0 || !self.hybrid.is_empty() {
            return false;
        }
        let mut index = 0;
        while index < self.symbols.len() {
            if self.symbols[index] != 0 {
                return false;
            }
            index += 1;
        }
        true
    }

    /// A cost of generic mana and colored or colorless symbols, by [`ManaColor`] index.
    pub const fn new(generic: u8, symbols: [u8; 6]) -> ManaCost {
        ManaCost {
            generic,
            symbols,
            x: 0,
            hybrid: Hybrid::NONE,
        }
    }

    /// A cost of generic mana only, such as {3}.
    pub const fn generic(n: u8) -> ManaCost {
        ManaCost::new(n, [0; 6])
    }

    /// A cost of {X} alone, such as Thieving Skydiver's kicker.
    pub const X: ManaCost = ManaCost {
        generic: 0,
        symbols: [0; 6],
        x: 1,
        hybrid: Hybrid::NONE,
    };

    /// Both costs together, X included: what
    /// ([CR 601.2f](https://yawgatog.com/resources/magic-rules/#R6012f)) totals as "the mana
    /// cost or alternative cost ..., plus all additional costs and cost increases".
    #[must_use]
    pub const fn plus(self, other: ManaCost) -> ManaCost {
        let mut sum = self;
        sum.generic = sum.generic.saturating_add(other.generic);
        let mut index = 0;
        while index < sum.symbols.len() {
            sum.symbols[index] = sum.symbols[index].saturating_add(other.symbols[index]);
            index += 1;
        }
        sum.x = sum.x.saturating_add(other.x);
        sum.hybrid = sum.hybrid.plus(other.hybrid);
        sum
    }

    /// This cost with X replaced by its announced value, as generic mana
    /// ([CR 107.4b](https://yawgatog.com/resources/magic-rules/#R1074b)): "Numerical symbols
    /// (such as {1}) and variable symbols (such as {X}) represent generic mana in costs."
    #[must_use]
    pub fn with_x(self, x: u64) -> ManaCost {
        let added = u64::from(self.x).saturating_mul(x);
        let generic = u64::from(self.generic).saturating_add(added);
        ManaCost {
            generic: u8::try_from(generic).unwrap_or(u8::MAX),
            x: 0,
            ..self
        }
    }

    /// The mana value ([CR 202.3](https://yawgatog.com/resources/magic-rules/#R2023)): "The
    /// mana value of an object is a number equal to the total amount of mana in its mana cost,
    /// regardless of color."
    ///
    /// A hybrid symbol counts one ([CR 202.3f]): "When calculating the mana value of an object
    /// with a hybrid mana symbol in its mana cost, use the largest component of each hybrid
    /// symbol." Both halves of a two-color hybrid symbol are one mana.
    ///
    /// [CR 202.3f]: https://yawgatog.com/resources/magic-rules/#R2023f
    pub fn mana_value(self) -> u8 {
        let value = self.generic + self.symbols.iter().sum::<u8>();
        if self.hybrid.is_empty() {
            value
        } else {
            // At most seven of each of ten pairs.
            value + u8::try_from(self.hybrid.total_cold()).unwrap_or(u8::MAX)
        }
    }

    /// This cost with every colored and hybrid symbol moved into its generic part, leaving
    /// `{C}` symbols untouched: what a player pays when they may spend mana as though it were
    /// mana of any color (see [CR 107.4c], see [CR 107.4e]).
    ///
    /// [CR 107.4c]: https://yawgatog.com/resources/magic-rules/#R1074c
    /// [CR 107.4e]: https://yawgatog.com/resources/magic-rules/#R1074e
    #[must_use]
    pub fn as_any_color(self) -> ManaCost {
        let colored = self.symbols[..5]
            .iter()
            .copied()
            .fold(0u8, u8::saturating_add);
        let hybrid = if self.hybrid.is_empty() {
            0
        } else {
            u8::try_from(self.hybrid.total_cold()).unwrap_or(u8::MAX)
        };
        let mut symbols = [0u8; 6];
        symbols[5] = self.symbols[5];
        ManaCost {
            generic: self.generic.saturating_add(colored).saturating_add(hybrid),
            symbols,
            x: self.x,
            hybrid: Hybrid::NONE,
        }
    }
}

impl<N, S: SymbolCount> ManaCost<N, S> {
    /// Changes the representation of the generic part, keeping the printed symbols.
    #[inline]
    pub fn map_generic<M>(self, convert: impl FnOnce(N) -> M) -> ManaCost<M, S> {
        ManaCost {
            generic: convert(self.generic),
            symbols: self.symbols,
            x: self.x,
            hybrid: self.hybrid,
        }
    }

    /// How many colored and colorless symbols it has, each hybrid symbol one of them
    /// ([CR 107.4e]): "A hybrid mana symbol is also a colored mana symbol".
    ///
    /// [CR 107.4e]: https://yawgatog.com/resources/magic-rules/#R1074e
    #[inline]
    pub fn payment_symbols(self) -> u64 {
        S::total_symbols(self)
    }

    /// How many of its symbols are Phyrexian, from 0 to 3, all of the color
    /// [`ManaCost::phyrexian_color`] gives.
    #[inline]
    pub fn phyrexian(&self) -> u8 {
        self.hybrid.phyrexian()
    }

    /// The color of its Phyrexian symbols, by [`ManaColor`] index: the one color among its
    /// colored symbols. None when it has no Phyrexian symbol.
    pub fn phyrexian_color(&self) -> Option<usize> {
        if self.phyrexian() == 0 {
            return None;
        }
        let mut c = 0;
        while c < 5 {
            if self.symbols[c] != S::NO_SYMBOLS {
                return Some(c);
            }
            c += 1;
        }
        None
    }

    /// The cost left once `life` of its Phyrexian symbols are paid with 2 life each
    /// ([CR 107.4f]): those symbols are gone, and the rest of its Phyrexian symbols are
    /// ordinary symbols of their color, to be paid with mana.
    ///
    /// [CR 107.4f]: https://yawgatog.com/resources/magic-rules/#R1074f
    #[must_use]
    pub fn paying_life(mut self, life: u8) -> ManaCost<N, S> {
        if let Some(color) = self.phyrexian_color() {
            let n = life.min(self.phyrexian());
            self.symbols[color] -= S::from(n);
        }
        self.hybrid = self.hybrid.with_phyrexian(0);
        self
    }
}

impl<N> ManaCost<N> {
    /// How many colored, colorless and hybrid symbols the compact cost holds.
    #[inline]
    pub fn symbol_count(self) -> u32 {
        let single = self.symbols.iter().map(|&n| u32::from(n)).sum::<u32>();
        if self.hybrid.is_empty() {
            single
        } else {
            single + self.hybrid.total_cold()
        }
    }
}

impl<N> ManaCost<N> {
    /// The colors of its colored symbols, a bit per [`ManaColor`] index, colorless {C}
    /// excluded: both halves of each hybrid symbol ([CR 202.2d]): "An object with one or more
    /// hybrid mana symbols ... in its mana cost is all of the colors of those mana symbols".
    ///
    /// [CR 202.2d]: https://yawgatog.com/resources/magic-rules/#R2022d
    pub const fn color_bits(&self) -> u8 {
        let mut bits = self.hybrid.colors();
        let mut c = 0;
        while c < 5 {
            if self.symbols[c] > 0 {
                bits |= 1 << c;
            }
            c += 1;
        }
        bits
    }
}

impl<N: Copy + Into<u64>, S: SymbolCount> ManaCost<N, S> {
    /// The amount of mana paying it takes once X is `x`.
    pub fn total(self, x: u64) -> u64 {
        self.generic
            .into()
            .saturating_add(self.payment_symbols())
            .saturating_add(u64::from(self.x).saturating_mul(x))
    }

    pub fn is_zero(self) -> bool {
        self.total(0) == 0 && self.x == 0
    }
}

/// Every field, but `hybrid` only where the cost has a hybrid or a Phyrexian symbol: a cost of
/// neither hashes as it did before costs held them, so the states the benchmark corpora pin by
/// their hashes still hash the same, and the many hashes of decisions that carry a cost hash no
/// more.
impl<N: std::hash::Hash, S: SymbolCount> std::hash::Hash for ManaCost<N, S> {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.generic.hash(h);
        self.symbols.hash(h);
        self.x.hash(h);
        if !self.hybrid.is_empty() {
            self.hybrid.hash(h);
        }
    }
}

/// Every field, but `hybrid` only where the cost has a hybrid symbol and `phyrexian` only
/// where it has a Phyrexian one: a cost of neither prints as it did before costs held them,
/// which names of mutants and test expectations quote.
impl<N: std::fmt::Debug, S: SymbolCount> std::fmt::Debug for ManaCost<N, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("ManaCost");
        d.field("generic", &self.generic)
            .field("symbols", &self.symbols)
            .field("x", &self.x);
        if self.hybrid.has_pairs() {
            d.field("hybrid", &self.hybrid);
        }
        if self.phyrexian() > 0 {
            d.field("phyrexian", &self.phyrexian());
        }
        d.finish()
    }
}

/// The two-color hybrid symbols of a cost, counted by pair ([CR 107.4e]): "Each one represents
/// a cost that can be paid in one of two ways, as represented by the two halves of the symbol.
/// A hybrid symbol such as {W/U} can be paid with either white or blue mana".
///
/// Three bits count each of the ten pairs of [`Hybrid::PAIRS`], up to seven symbols of a pair:
/// Figure of Destiny's six {R/W} are the most a printed cost has. The counts take four bytes,
/// which keeps [`ManaCost`] small enough for a decision's prompt (`Prompt`) and an ability
/// to keep their sizes. A cost of no hybrid symbol has no pair counted, so a payment checks
/// [`Hybrid::is_empty`] once and goes on as before.
///
/// The ten counts take thirty bits. The last two count the cost's Phyrexian symbols, from 0
/// to 3 ([`Hybrid::phyrexian`]), which the cost's `symbols` also hold as symbols of their
/// color: every other method here reads the pairs alone.
///
/// Monocolored hybrid symbols ({2/W}, {C/W}) are not held yet: a card with one is not
/// complete ([`crate::mana_notation::read`] refuses it) until a card that needs it adds it
/// here.
///
/// [CR 107.4e]: https://yawgatog.com/resources/magic-rules/#R1074e
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Hybrid([u8; 4]);

/// Each pair with its count, such as `Hybrid { W/B: 2 }`.
impl std::fmt::Debug for Hybrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const LETTERS: [char; 5] = ['W', 'U', 'B', 'R', 'G'];
        f.write_str("Hybrid {")?;
        for (i, (pair, n)) in self.pairs().enumerate() {
            let mut halves = (0..5).filter(|&c| pair & (1 << c) != 0).map(|c| LETTERS[c]);
            let (a, b) = (halves.next().unwrap_or('?'), halves.next().unwrap_or('?'));
            let sep = if i == 0 { " " } else { ", " };
            write!(f, "{sep}{a}/{b}: {n}")?;
        }
        f.write_str(" }")
    }
}

impl Hybrid {
    pub const NONE: Hybrid = Hybrid([0; 4]);

    /// The ten pairs, each as a bit per [`ManaColor`] index, in the order Oracle text writes
    /// them: the allied pairs {W/U}, {U/B}, {B/R}, {R/G}, {G/W}, then the enemy pairs {W/B},
    /// {U/R}, {B/G}, {R/W}, {G/U}.
    pub const PAIRS: [u8; 10] = crate::mana_notation::HYBRID_PAIRS;

    /// The most symbols of one pair it counts.
    pub const MOST: u8 = 7;

    /// The bits of the word that count the pairs: the two above them count Phyrexian symbols.
    const PAIR_BITS: u32 = (1 << 30) - 1;

    /// The pairs' counts, with the Phyrexian count masked off.
    const fn word(self) -> u32 {
        u32::from_le_bytes(self.0) & Hybrid::PAIR_BITS
    }

    /// The whole word, Phyrexian count included.
    const fn raw(self) -> u32 {
        u32::from_le_bytes(self.0)
    }

    /// How many of the cost's symbols are Phyrexian, from 0 to 3 (see [`ManaCost::phyrexian`]).
    #[inline]
    pub const fn phyrexian(self) -> u8 {
        (self.raw() >> 30) as u8
    }

    /// The same with `n` Phyrexian symbols, at most three.
    #[must_use]
    pub const fn with_phyrexian(self, n: u8) -> Hybrid {
        let n = if n > 3 { 3 } else { n };
        Hybrid::of_word(self.word() | ((n as u32) << 30))
    }

    const fn of_word(word: u32) -> Hybrid {
        Hybrid(word.to_le_bytes())
    }

    /// The index in [`Hybrid::PAIRS`] of the pair of `colors`, two bits of
    /// [`ManaColor`] indices.
    pub const fn pair(colors: u8) -> Option<usize> {
        let mut i = 0;
        while i < Hybrid::PAIRS.len() {
            if Hybrid::PAIRS[i] == colors {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Whether it has no symbol and no Phyrexian count: the one test a payment makes before it
    /// goes on as for a cost of no hybrid symbol. A cost with Phyrexian symbols and no pair
    /// takes the paths of hybrid costs, which find no pair in it.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.raw() == 0
    }

    /// Whether it counts a symbol of some pair.
    pub const fn has_pairs(self) -> bool {
        self.word() != 0
    }

    /// How many symbols of the pair at `pair` in [`Hybrid::PAIRS`] it has.
    pub const fn count(self, pair: usize) -> u8 {
        ((self.word() >> (3 * pair)) & 0b111) as u8
    }

    /// The same with `n` symbols of the pair at `pair`, at most [`Hybrid::MOST`].
    #[must_use]
    pub const fn with_count(self, pair: usize, n: u8) -> Hybrid {
        let n = if n > Hybrid::MOST { Hybrid::MOST } else { n };
        let shift = 3 * pair;
        Hybrid::of_word((self.raw() & !(0b111 << shift)) | ((n as u32) << shift))
    }

    /// How many symbols it has in all: the counts' low, middle and high bits, each set of
    /// bits counted at once.
    pub const fn total(self) -> u32 {
        const LOW: u32 = 0b001_001_001_001_001_001_001_001_001_001;
        let word = self.word();
        (word & LOW).count_ones()
            + 2 * (word & (LOW << 1)).count_ones()
            + 4 * (word & (LOW << 2)).count_ones()
    }

    /// The colors of its symbols, a bit per [`ManaColor`] index.
    pub const fn colors(self) -> u8 {
        let mut bits = 0;
        let mut i = 0;
        while i < Hybrid::PAIRS.len() {
            if self.count(i) > 0 {
                bits |= Hybrid::PAIRS[i];
            }
            i += 1;
        }
        bits
    }

    /// [`Hybrid::total`], out of line: the costs a game with no hybrid symbol pays read only
    /// [`Hybrid::is_empty`].
    #[cold]
    #[inline(never)]
    fn total_cold(self) -> u32 {
        self.total()
    }

    /// Both costs' symbols, each pair's count at most [`Hybrid::MOST`], and their Phyrexian
    /// symbols, at most three.
    #[must_use]
    pub const fn plus(self, other: Hybrid) -> Hybrid {
        if other.is_empty() {
            return self;
        }
        let mut sum = self.with_phyrexian(self.phyrexian() + other.phyrexian());
        if !other.has_pairs() {
            return sum;
        }
        let mut i = 0;
        while i < Hybrid::PAIRS.len() {
            sum = sum.with_count(i, self.count(i) + other.count(i));
            i += 1;
        }
        sum
    }

    /// Each pair it has symbols of, as a bit per [`ManaColor`] index, with how many.
    pub fn pairs(self) -> impl Iterator<Item = (u8, u8)> {
        (0..Hybrid::PAIRS.len())
            .map(move |i| (Hybrid::PAIRS[i], self.count(i)))
            .filter(|&(_, n)| n > 0)
    }

    /// Subtracts the pair counts in `paid`, leaving the Phyrexian count intact.
    ///
    /// # Panics
    ///
    /// If any pair has been overpaid.
    #[must_use]
    pub fn after_paying(self, paid: Hybrid) -> Hybrid {
        let mut remaining = self;
        for (colors, count) in paid.pairs() {
            let index = Hybrid::pair(colors).expect("a hybrid pair");
            remaining = remaining.with_count(index, self.count(index) - count);
        }
        remaining
    }

    /// The same with one symbol of `colors`' pair fewer.
    ///
    /// # Panics
    ///
    /// If it has no symbol of that pair.
    #[must_use]
    pub fn without_one(self, colors: u8) -> Hybrid {
        let pair = Hybrid::pair(colors).expect("a hybrid pair");
        let n = self.count(pair);
        assert!(n > 0, "a hybrid symbol of the pair");
        self.with_count(pair, n - 1)
    }
}

/// A kind of mana: the five colors and colorless.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ManaColor {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colorless,
}

impl ManaColor {
    /// Every kind, in the order W, U, B, R, G, C that indexes [`ManaCost::symbols`].
    pub const ALL: [ManaColor; 6] = [
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
        ManaColor::Colorless,
    ];

    /// Its index in [`ManaColor::ALL`].
    pub const fn index(self) -> usize {
        self as usize
    }
}

// `ManaColor::index` is the discriminant, so `ManaColor::ALL` lists the kinds in declaration
// order.
const _: () = {
    let mut i = 0;
    while i < ManaColor::ALL.len() {
        assert!(ManaColor::ALL[i].index() == i);
        i += 1;
    }
};

/// What a mana ability can produce: a set of [`ManaColor`]s and how much.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ManaSet {
    /// A bit per [`ManaColor`].
    pub colors: u8,
    pub amount: u8,
}

impl ManaSet {
    pub const NONE: ManaSet = ManaSet {
        colors: 0,
        amount: 0,
    };

    /// One mana of one kind.
    pub const fn one(color: ManaColor) -> ManaSet {
        ManaSet {
            colors: 1 << color.index(),
            amount: 1,
        }
    }

    /// `amount` mana of one kind, as "Add {U}{U}." says.
    pub const fn of(color: ManaColor, amount: u8) -> ManaSet {
        ManaSet {
            colors: 1 << color.index(),
            amount,
        }
    }

    /// `amount` mana of any one color, as "Add three mana of any one color." says: the
    /// five colors, not colorless.
    pub const fn any_color(amount: u8) -> ManaSet {
        ManaSet {
            colors: 0b1_1111,
            amount,
        }
    }

    pub fn includes(self, color: ManaColor) -> bool {
        self.colors & (1 << color.index()) != 0
    }
}

/// One part of what a mana ability makes: `amount` units of mana of the kinds in `kinds`. A
/// mana ability's product is a list of terms ([`crate::Ability::product`]), so "Add {W}{U}."
/// is a term of {W} and a term of {U}, and "Add {B} for each Swamp you control." is one term
/// whose amount counts the Swamps.
///
/// Where `kinds` has more than one kind, `uniform` says how the kinds are chosen
/// ([CR 106.1b]): "There are six types of mana: white, blue, black, red, green, and
/// colorless." With
/// `uniform` false each unit may be any kind of `kinds`, chosen apart, as "Add {W}{W}, {W}{U},
/// or {U}{U}." makes two units each white or blue. With `uniform` true all its units are one
/// kind chosen from `kinds`, as "Add three mana of any one color." says. Of a term of one
/// kind, `uniform` says nothing, and the builders set it false.
///
/// [CR 106.1b]: https://yawgatog.com/resources/magic-rules/#R1061b
/// The kinds of mana a [`Term`] can produce, fixed or read from the game state.
///
/// [CR 106.7]: https://yawgatog.com/resources/magic-rules/#R1067
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kinds {
    /// A fixed set of mana types, a bit per [`ManaColor`].
    Fixed(u8),
    /// Any type of mana that a permanent matching the filter could produce ([CR 106.7]):
    /// "Some abilities produce mana based on the type of mana another permanent or permanents
    /// 'could produce.' The type of mana a permanent could produce at any time includes any
    /// type of mana that an ability of that permanent would produce if the ability were to
    /// resolve at that time, taking into account any applicable replacement effects in any
    /// possible order."
    CouldProduce(&'static Filter),
    /// The colors of the cards exiled with the source by a linked ability.
    ColorsOfExiledWithThis,
    /// The colors in the color identity of the commander of the ability's controller, as
    /// "Add one mana of any color in your commander's color identity." says. A player with no
    /// commander has no such colors, and the term makes no mana ([CR 903.4f]): "If an ability
    /// refers to the colors or number of colors in a commander's color identity, that quality
    /// is undefined if that player doesn't have a commander. That part of the ability won't do
    /// anything."
    ///
    /// [CR 903.4f]: https://yawgatog.com/resources/magic-rules/#R9034f
    CommanderIdentity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Term {
    /// The kinds of mana this term can produce.
    pub kinds: Kinds,
    pub amount: Amount,
    pub uniform: bool,
}

impl Term {
    /// `amount` mana of one kind, as "{U}{U}" in "Add {U}{U}." says.
    pub const fn of(color: ManaColor, amount: u8) -> Term {
        Term {
            kinds: Kinds::Fixed(1 << color.index()),
            amount: Amount::Fixed(amount),
            uniform: false,
        }
    }

    /// One mana of one kind, as "{W}" in "Add {W}{U}." says.
    pub const fn one(color: ManaColor) -> Term {
        Term::of(color, 1)
    }

    /// `amount` mana of one kind for each of what `amount` counts, as "Add {B} for each Swamp
    /// you control." says.
    pub const fn counted(color: ManaColor, amount: Amount) -> Term {
        Term {
            kinds: Kinds::Fixed(1 << color.index()),
            amount,
            uniform: false,
        }
    }

    /// `amount` units, each of any kind of `kinds` chosen apart, as "Add {W}{W}, {W}{U}, or
    /// {U}{U}." says of two units of {W} and {U}.
    pub const fn each_of(kinds: u8, amount: u8) -> Term {
        Term {
            kinds: Kinds::Fixed(kinds),
            amount: Amount::Fixed(amount),
            uniform: false,
        }
    }

    /// One mana of any type that a permanent matching `filter` could produce ([CR 106.7]).
    ///
    /// [CR 106.7]: https://yawgatog.com/resources/magic-rules/#R1067
    pub const fn could_produce(filter: &'static Filter) -> Term {
        Term {
            kinds: Kinds::CouldProduce(filter),
            amount: Amount::Fixed(1),
            uniform: false,
        }
    }

    /// One mana of any of the colors of the cards exiled with this permanent.
    pub const fn colors_of_exiled_with_this() -> Term {
        Term {
            kinds: Kinds::ColorsOfExiledWithThis,
            amount: Amount::Fixed(1),
            uniform: false,
        }
    }

    /// `amount` mana, each of any color in the color identity of the controller's commander
    /// ([`Kinds::CommanderIdentity`]), as "Add one mana of any color in your commander's color
    /// identity." says.
    pub const fn commander_identity(amount: u8) -> Term {
        Term {
            kinds: Kinds::CommanderIdentity,
            amount: Amount::Fixed(amount),
            uniform: false,
        }
    }

    /// The term of a [`ManaSet`]: `amount` mana of one kind of its colors.
    pub const fn of_set(set: ManaSet) -> Term {
        Term {
            kinds: Kinds::Fixed(set.colors),
            amount: Amount::Fixed(set.amount),
            uniform: set.colors.count_ones() > 1,
        }
    }

    /// The [`ManaSet`] that says the same as this term, if one does: a fixed amount, of one
    /// kind, of units of one kind together ([`Term::uniform`]), or a single unit.
    pub const fn as_set(self) -> Option<ManaSet> {
        let (Kinds::Fixed(colors), Amount::Fixed(amount)) = (self.kinds, self.amount) else {
            return None;
        };
        if colors.is_power_of_two() || self.uniform || amount == 1 {
            Some(ManaSet { colors, amount })
        } else {
            None
        }
    }
}

/// What the mana a mana ability makes may be spent on, and what it does to the spell it pays
/// for ([CR 106.6]): "Some spells or abilities that produce mana restrict how that mana can be
/// spent, have an additional effect that affects the spell or ability that mana is spent on,
/// ... This doesn't affect the mana's type." "Spend this mana only to cast a creature spell
/// of the chosen type, and that spell can't be countered" is the creature spells, of the
/// chosen type, with "can't be countered" as the rider.
///
/// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
#[derive(Clone, Copy, Debug)]
pub struct ManaRestriction {
    /// The spells it may be spent to cast, read of each spell's own characteristics.
    pub cast: Filter,
    /// The permanents whose activated abilities it may also be spent to activate, read of each
    /// permanent's characteristics as it is: "or activate abilities of colorless Eldrazi". A
    /// card that is not on the battlefield is no permanent, so the mana pays for none of its
    /// abilities. `None` where the mana pays only for spells.
    pub abilities: Option<&'static Filter>,
    /// Whether the spell must also have the creature type the mana's source chose as it
    /// entered ([`crate::Replacement::choose_as_enters`]). The type is remembered with the
    /// mana as it is made: the source may be gone by the time the mana is spent.
    pub of_chosen_type: bool,
    /// What it does to the spell it is spent on: a rule change on that spell, for as long as
    /// the spell is on the stack.
    pub rider: Option<&'static RuleChange>,
}

/// A mana cost in Scryfall's notation, parsed at compile time: `mana("{1}{U}")`. For costs
/// that are not a card's printed mana cost, such as a kicker cost or what "unless they pay"
/// asks for.
///
/// It reads the symbols a [`ManaCost`] can hold, as [`crate::mana_notation::read`] says.
///
/// # Panics
///
/// On anything else, monocolored hybrid and snow symbols included, and on Phyrexian symbols
/// [`crate::mana_notation::read`] refuses: in a `const` or `static`, at compile time.
pub const fn mana(notation: &str) -> ManaCost {
    match parse_mana(notation) {
        Ok(cost) => cost,
        Err(why) => panic!("{}", why),
    }
}

/// Parses a printed mana cost supplied at runtime.
///
/// # Errors
///
/// The notation contains a symbol this cost cannot represent.
pub const fn parse_mana(notation: &str) -> Result<ManaCost, &'static str> {
    match crate::mana_notation::read(notation) {
        // The notation's symbols are in the order W, U, B, R, G, C, as `ManaColor` indexes
        // them.
        Ok(read) => Ok(ManaCost {
            generic: read.generic,
            symbols: read.symbols,
            x: read.x,
            hybrid: Hybrid(read.hybrid.to_le_bytes()),
        }),
        Err(why) => Err(why),
    }
}

/// The intrinsic mana ability of each basic land type, in the order of
/// [`crate::BasicLandTypes`] and of the mana each makes, W, U, B, R, G ([CR 305.6]): "An
/// object with the land card type and a basic land type has the intrinsic ability '{T}: Add
/// [mana symbol],' even if the text box doesn't actually contain that text or the object has
/// no text box. For Plains, [mana symbol] is {W}; for Islands, {U}; for Swamps, {B}; for
/// Mountains, {R}; and for Forests, {G}." The engine activates one of these for a land that
/// has the ability without its face writing it out ([`crate::Keywords::PLAINS_MANA`]).
///
/// [CR 305.6]: https://yawgatog.com/resources/magic-rules/#R3056
pub static INTRINSIC_MANA: [crate::Ability; 5] = [
    crate::Ability::tap_for_mana(ManaSet::one(ManaColor::White)),
    crate::Ability::tap_for_mana(ManaSet::one(ManaColor::Blue)),
    crate::Ability::tap_for_mana(ManaSet::one(ManaColor::Black)),
    crate::Ability::tap_for_mana(ManaSet::one(ManaColor::Red)),
    crate::Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
];

#[cfg(test)]
mod tests;
