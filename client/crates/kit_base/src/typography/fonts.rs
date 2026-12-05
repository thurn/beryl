//! The fonts embedded in the client core (docs/beryl-3d.md, "Determinism": no system fonts at
//! run time). Text is laid out with these files alone, so a line breaks in the same place on
//! every run.
//!
//! Cinzel, Crimson Pro and Open Sans are variable fonts committed in `fonts/`, from which
//! parley selects any weight. The serif face ([`Font::Serif`]) is Tinos, a metric-compatible
//! replacement for Times New Roman committed in `fonts/` as four static faces (regular, bold,
//! italic and bold italic). Each font's licence lies beside it in `fonts/`.

include!(concat!(env!("OUT_DIR"), "/serif.rs"));

/// One embedded font file.
#[derive(Clone, Copy, Debug)]
pub struct FontFile {
    pub font: Font,
    /// The file's name in `fonts/`.
    pub file: &'static str,
    pub data: &'static [u8],
}

/// An embedded font, by the index of its regular face in [`ALL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Font {
    /// Cinzel, the display face.
    Cinzel,
    /// Crimson Pro, the web's card face (`--font-card`): card names, rules text, life totals
    /// and the numbers on a card's badges.
    CrimsonPro,
    /// Open Sans, for interface text.
    OpenSans,
    /// The font for inline symbols.
    Symbols,
    /// The serif face (`--font-serif`), for titles, buttons and captions: Tinos, which shares
    /// Times New Roman's metrics. Tinos is not variable, so it has a regular, a bold, an italic
    /// and a bold italic file, and [`Font::face`] picks one.
    Serif,
}

/// The index in [`ALL`] of the serif face's bold file, which no [`Font`] names.
const SERIF_BOLD: u8 = 5;

/// The index in [`ALL`] of the serif face's italic file; its bold italic file follows it.
const SERIF_ITALIC: u8 = 6;

impl Font {
    /// The font's family name as the web interface's CSS names it, without the `Variable`
    /// that its variable fonts' names end in. For [`Font::Serif`], the family it is drawn in.
    #[must_use]
    pub fn family(self) -> &'static str {
        match self {
            Self::Cinzel => "Cinzel",
            Self::CrimsonPro => "Crimson Pro",
            Self::OpenSans => "Open Sans",
            Self::Symbols => "Symbols",
            Self::Serif => SERIF_FAMILY,
        }
    }

    /// The font's regular file.
    #[must_use]
    pub fn file(self) -> &'static FontFile {
        &ALL[self as usize]
    }

    /// The index in [`ALL`] of the file that draws the font at CSS weight `weight`, italic when
    /// `italic` is set (CSS `font-style: italic`). Only the serif face has more than one file:
    /// as CSS matches a weight when only 400 and 700 exist, a weight above 500 is drawn bold
    /// and any other regular. An italic is drawn from an italic file where the serif face has
    /// one ([`SERIF_HAS_ITALIC`]); every other font draws its italics upright.
    ///
    /// Shaped text does not need this: parley picks the file by weight and slant itself, and
    /// each placed glyph names the file it chose. A caller that has no shaped text, such as
    /// one that prepares glyphs ahead of time from a character map, does.
    #[must_use]
    pub fn face(self, weight: u16, italic: bool) -> u8 {
        if self != Self::Serif {
            return self as u8;
        }
        let bold = weight > 500;
        match (italic && SERIF_HAS_ITALIC, bold) {
            (false, false) => self as u8,
            (false, true) => SERIF_BOLD,
            (true, false) => SERIF_ITALIC,
            (true, true) => SERIF_ITALIC + 1,
        }
    }

    /// The fonts a run in this font is shaped with, in order: the font itself, then the symbols
    /// font. Parley takes each character from the first of them that has it, so a character
    /// the font lacks is drawn from a later one rather than as its missing-character box. A
    /// script font registered at run time follows these (`kit_text`'s `Faces`).
    #[must_use]
    pub const fn chain(self) -> &'static [Font] {
        match self {
            Self::Cinzel => &[Self::Cinzel, Self::Symbols],
            Self::CrimsonPro => &[Self::CrimsonPro, Self::Symbols],
            Self::OpenSans => &[Self::OpenSans, Self::Symbols],
            Self::Symbols => &[Self::Symbols],
            Self::Serif => &[Self::Serif, Self::Symbols],
        }
    }
}

/// Every [`Font`], in its order.
pub const FONTS: [Font; 5] = [
    Font::Cinzel,
    Font::CrimsonPro,
    Font::OpenSans,
    Font::Symbols,
    Font::Serif,
];

/// Every embedded font file: each [`Font`]'s regular file in the order of [`Font`], then the
/// serif face's bold, italic and bold italic. A [`GlyphKey`](crate::atlas::GlyphKey) names its
/// file by its index here.
pub static ALL: [FontFile; 8] = [
    FontFile {
        font: Font::Cinzel,
        file: "Cinzel.ttf",
        data: include_bytes!("../../fonts/Cinzel.ttf"),
    },
    FontFile {
        font: Font::CrimsonPro,
        file: "CrimsonPro.ttf",
        data: include_bytes!("../../fonts/CrimsonPro.ttf"),
    },
    FontFile {
        font: Font::OpenSans,
        file: "OpenSans.ttf",
        data: include_bytes!("../../fonts/OpenSans.ttf"),
    },
    FontFile {
        font: Font::Symbols,
        file: "symbols.ttf",
        data: include_bytes!("../../fonts/symbols.ttf"),
    },
    FontFile {
        font: Font::Serif,
        file: SERIF_REGULAR_FILE,
        data: SERIF_REGULAR,
    },
    FontFile {
        font: Font::Serif,
        file: SERIF_BOLD_FILE,
        data: SERIF_BOLD_DATA,
    },
    FontFile {
        font: Font::Serif,
        file: SERIF_ITALIC_FILE,
        data: SERIF_ITALIC_DATA,
    },
    FontFile {
        font: Font::Serif,
        file: SERIF_BOLD_ITALIC_FILE,
        data: SERIF_BOLD_ITALIC_DATA,
    },
];

/// Registers each file of [`ALL`] once through `register`, which returns the family name the
/// file's font has, and returns the family name of every file of [`ALL`] in its order.
pub fn register_all(register: impl FnMut(&'static FontFile) -> String) -> Vec<String> {
    ALL.iter().map(register).collect()
}
