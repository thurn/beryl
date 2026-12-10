//! The five colors and sets of them, for a card's color identity.

/// One of the five colors (CR 105.1: "There are five colors in the Magic game: white, blue,
/// black, red, and green.").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Color {
    White,
    Blue,
    Black,
    Red,
    Green,
}

impl Color {
    /// Every color, in the order of the color letters `WUBRG`.
    pub const ALL: [Color; 5] = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ];

    /// The color for one of Scryfall's letters, `W`, `U`, `B`, `R` or `G`.
    #[must_use]
    pub fn from_letter(letter: &str) -> Option<Color> {
        match letter {
            "W" => Some(Color::White),
            "U" => Some(Color::Blue),
            "B" => Some(Color::Black),
            "R" => Some(Color::Red),
            "G" => Some(Color::Green),
            _ => None,
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A set of colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ColorSet(u8);

impl ColorSet {
    /// The colorless set.
    pub const EMPTY: ColorSet = ColorSet(0);

    #[must_use]
    pub const fn contains(self, color: Color) -> bool {
        self.0 & color.bit() != 0
    }

    /// Whether every color in `self` is in `other`.
    #[must_use]
    pub const fn is_subset_of(self, other: ColorSet) -> bool {
        self.0 & !other.0 == 0
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn insert(&mut self, color: Color) {
        self.0 |= color.bit();
    }

    /// The colors in the set, in `WUBRG` order.
    pub fn iter(self) -> impl Iterator<Item = Color> {
        Color::ALL.into_iter().filter(move |&c| self.contains(c))
    }
}

impl FromIterator<Color> for ColorSet {
    fn from_iter<I: IntoIterator<Item = Color>>(colors: I) -> Self {
        let mut set = ColorSet::EMPTY;
        for color in colors {
            set.insert(color);
        }
        set
    }
}
