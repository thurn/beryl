//! What a permanent's badges say: the plaque's power and toughness or loyalty, inked against
//! the printed numbers, and the count of each kind of counter, as pieces of shaped text.

use beryl_protocol::protocol::{Counter, CounterView, ObjectView};

use crate::faces::ListedFace;
use kit_base::tokens::{badge, color};

/// Glyphs the badge atlas shapes. Digits are indexed by their value, followed by signs
/// and the letters used for Roman numerals.
pub const GLYPHS: [&str; 19] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "+", "-", "/", "×", "I", "V", "X", "L", "C",
];
const PLUS: usize = 10;
const MINUS: usize = 11;
const SLASH: usize = 12;
const TIMES: usize = 13;
const ROMAN: usize = 14;

/// A signed 64-bit power and toughness pair takes at most 41 pieces (`-9223372036854775808/-9223372036854775808`).
/// A Roman numeral through 255 uses at most nine.
const LONGEST: usize = 42;

/// How a number reads against the one printed on the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Printed,
    Up,
    Down,
}

impl Tone {
    fn of(now: i64, printed: Option<i32>) -> Self {
        match printed.map(|printed| now.cmp(&i64::from(printed))) {
            Some(std::cmp::Ordering::Greater) => Self::Up,
            Some(std::cmp::Ordering::Less) => Self::Down,
            _ => Self::Printed,
        }
    }

    /// The ink of a number on the pale plaque (`.card-pt b` and `toneClass`).
    fn ink(self) -> [u8; 4] {
        match self {
            Self::Printed => badge::PLAQUE_INK,
            Self::Up => color::STAT_UP_INK,
            Self::Down => color::STAT_DOWN_INK,
        }
    }
}

/// One glyph piece of a badge's label, with its ink and whether it belongs to a raised or
/// lowered number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    pub glyph: usize,
    pub ink: [u8; 4],
    pub tone: Tone,
}

/// A badge's text: up to `LONGEST` pieces, each with its ink and tone.
#[derive(Clone, Copy)]
pub struct Label {
    pieces: [Piece; LONGEST],
    len: usize,
}

impl Default for Label {
    fn default() -> Self {
        Self {
            pieces: [Piece::default(); LONGEST],
            len: 0,
        }
    }
}

impl Label {
    /// The size of a pile of identical cards, preceded by a multiplication sign.
    #[must_use]
    pub fn copies(value: u16) -> Self {
        let mut label = Self::default();
        label.push(TIMES, badge::COUNT_INK);
        label.number(i64::from(value), badge::COUNT_INK);
        label
    }

    /// A Roman numeral assembled from the badge atlas's letter glyphs.
    #[must_use]
    pub fn roman(mut chapter: u8, ink: [u8; 4]) -> Self {
        let mut label = Self::default();
        // Glyph indices at ROMAN, in order: I, V, X, L, C.
        for (value, glyphs) in [
            (100, &[4][..]),
            (90, &[2, 4][..]),
            (50, &[3][..]),
            (40, &[2, 3][..]),
            (10, &[2][..]),
            (9, &[0, 2][..]),
            (5, &[1][..]),
            (4, &[0, 1][..]),
            (1, &[0][..]),
        ] {
            while chapter >= value {
                chapter -= value;
                for glyph in glyphs {
                    label.push(ROMAN + glyph, ink);
                }
            }
        }
        label
    }

    fn push(&mut self, piece: usize, ink: [u8; 4]) {
        self.push_toned(piece, ink, Tone::Printed);
    }

    fn push_toned(&mut self, glyph: usize, ink: [u8; 4], tone: Tone) {
        if self.len < LONGEST {
            self.pieces[self.len] = Piece { glyph, ink, tone };
            self.len += 1;
        }
    }

    /// The count on a counter's disc, after its sign when `signed` and the counter has one: with
    /// Colourblind indicators on, a +1/+1 counter's disc reads `+2` and a -1/-1 counter's `-2`,
    /// because their green and red inks alone do not tell them apart.
    #[must_use]
    pub fn counter(disc: Disc, signed: bool) -> Self {
        let mut label = Self::default();
        match disc.sign {
            Some(Sign::Plus) if signed => label.push(PLUS, disc.ink),
            Some(Sign::Minus) if signed => label.push(MINUS, disc.ink),
            _ => {}
        }
        label.number(disc.count, disc.ink);
        label
    }

    /// `value` as pieces, with a minus sign when it is below zero.
    pub fn number(&mut self, value: i64, ink: [u8; 4]) {
        self.number_with_tone(value, ink, Tone::Printed);
    }

    fn number_with_tone(&mut self, value: i64, ink: [u8; 4], tone: Tone) {
        if value < 0 {
            self.push_toned(MINUS, ink, tone);
        }
        let mut magnitude = value.unsigned_abs();
        let mut digits = [0_usize; 20];
        let mut count = 0;
        loop {
            digits[count] = (magnitude % 10) as usize;
            count += 1;
            magnitude /= 10;
            if magnitude == 0 {
                break;
            }
        }
        for &digit in digits[..count].iter().rev() {
            self.push_toned(digit, ink, tone);
        }
    }

    /// Glyph indices in display order, each with its ink and tone.
    #[must_use]
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces[..self.len]
    }

    /// Number of contiguous raised or lowered runs in this label.
    #[must_use]
    pub fn tone_bar_count(&self) -> usize {
        let mut count = 0;
        let mut prev = Tone::Printed;
        for piece in self.pieces() {
            if piece.tone != Tone::Printed && piece.tone != prev {
                count += 1;
            }
            prev = piece.tone;
        }
        count
    }
}

/// The plaque's label and fill: power and toughness for a creature, loyalty for a
/// planeswalker, or none.
#[must_use]
pub fn plaque(object: &ObjectView, face: Option<&ListedFace>) -> Option<(Label, [u8; 4])> {
    let fill = match face.map_or(&[][..], |face| face.colors.as_slice()) {
        [] => badge::PLAQUE_COLORLESS,
        [only] => match only.as_str() {
            "W" => badge::PLAQUE_WHITE,
            "U" => badge::PLAQUE_BLUE,
            "B" => badge::PLAQUE_BLACK,
            "R" => badge::PLAQUE_RED,
            "G" => badge::PLAQUE_GREEN,
            _ => badge::PLAQUE_COLORLESS,
        },
        _ => badge::PLAQUE_GOLD,
    };
    let mut label = Label::default();
    if let Some(pt) = object.pt {
        let printed = face.and_then(|face| face.printed);
        let power = Tone::of(pt.power, printed.map(|[power, _]| power));
        let toughness = if object.damage > 0 {
            Tone::Down
        } else {
            Tone::of(pt.toughness, printed.map(|[_, toughness]| toughness))
        };
        label.number_with_tone(pt.power, power.ink(), power);
        label.push(SLASH, badge::PLAQUE_INK);
        label.number_with_tone(
            pt.toughness.saturating_sub(object.damage).max(0),
            toughness.ink(),
            toughness,
        );
        return Some((label, fill));
    }
    let loyalty = object
        .counters
        .iter()
        .find(|counter| counter.kind == Counter::Loyalty)?;
    label.number(loyalty.count, badge::PLAQUE_INK);
    Some((label, fill))
}

/// Which way a counter moves power and toughness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Plus,
    Minus,
}

/// One counter disc: its count, the ink of its number, and the sign a +1/+1 or -1/-1 counter
/// carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disc {
    pub count: i64,
    pub ink: [u8; 4],
    pub sign: Option<Sign>,
}

/// The count of each kind of counter on `object` but the loyalty its plaque shows, and the
/// color its number is drawn in: the bright stat colors for +1/+1 and -1/-1 counters, and the
/// disc's pale ink for every other kind. The manual table's named counters have a row of their
/// own.
///
/// A planeswalker that is also a creature, as Kaito, Bane of Nightmares is on his controller's
/// turn, has power and toughness on its plaque, so its loyalty comes first among the discs: MTG
/// Arena keeps his loyalty shield at the card's upper right edge, below the name bar, while
/// his 3/4 stands at the lower right (`0VsYGs88NXA` 31:16).
pub fn counters(object: &ObjectView) -> impl Iterator<Item = Disc> + '_ {
    let loyalty_on_disc = object.pt.is_some();
    let shown =
        move |counter: &&CounterView| counter.count != 0 && counter.kind == Counter::Loyalty;
    let loyalty = object
        .counters
        .iter()
        .filter(move |counter| loyalty_on_disc && shown(counter));
    let others = object
        .counters
        .iter()
        .filter(|counter| counter.kind != Counter::Loyalty && counter.count != 0);
    loyalty.chain(others).map(|counter| {
        let (ink, sign) = match counter.kind {
            Counter::PlusOne => (color::STAT_UP, Some(Sign::Plus)),
            Counter::MinusOne => (color::STAT_DOWN, Some(Sign::Minus)),
            _ => (badge::COUNTER_DISC_INK, None),
        };
        Disc {
            count: counter.count,
            ink,
            sign,
        }
    })
}
