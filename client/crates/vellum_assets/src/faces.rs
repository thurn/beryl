//! A match's faces as the asset workers prepare them (docs/vellum-3d.md, "Card faces",
//! "Preparation"). The host supplies the faces a match shows in [`FaceId`] order. Each face's
//! index is also its layer in the board-size texture array.

use std::fmt::Write as _;

use kit_base::atlas::FaceId;

/// Scryfall's card image host, which `card_records::image` puts before a face's path.
const IMAGES: &str = "https://cards.scryfall.io";
/// Scryfall's card back host, which `card_records` puts before the card back's path.
const BACKS: &str = "https://backs.scryfall.io";

/// The English scan path and cache key to use when a localized scan is missing on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackScan {
    /// The English scan's path for `vellum_art::ArtCache::request`.
    pub scan: String,
    /// The English picture's identity in the compressed cache, with the same suffixes as
    /// [`MatchFace::key`], so English cache keys are unchanged.
    pub key: String,
}

/// One face of the match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchFace {
    /// The scan's path for `vellum_art::ArtCache::request`, such as
    /// `/large/front/a/b/ab12….jpg`, or `/backs/large/0/a/0aee….jpg` for the card back.
    pub scan: String,
    /// The picture's identity in the compressed cache: the printing's Scryfall id and the side,
    /// or `back-` and the card back's id.
    pub key: String,
    /// When `scan` names a localized printing, the English scan and cache key to use if the
    /// server does not have the localized image.
    pub fallback: Option<FallbackScan>,
    /// The name Vellum's drawn frame prints (always English).
    pub name: String,
    /// The face's colors as the card store gives them (`W`, `U`, `B`, `R`, `G`), which choose
    /// the drawn frame's palette.
    pub colors: Vec<String>,
    /// The words the drawn frame prints (always English).
    pub text: FaceText,
    /// For a face that shows an ability on the stack, the ability its plate says. A plate's
    /// English text stays English over a localized scan.
    pub plate: Option<Plate>,
    /// For a face whose cost a cost reduction changed, the mana cost its scan prints. The face
    /// is the scan with the current cost, `text.mana_cost`, drawn over the scan's cost corner
    /// (`frame::cost_over`). `None` when the scan's cost is the current one.
    pub printed_cost: Option<String>,
    /// For a face whose type line an effect changed, the type line its scan prints. The face is
    /// the scan with the current type line, `text.type_line`, drawn over the printed one
    /// (`frame::type_line_over`). `None` when the scan's type line is the current one.
    pub printed_type_line: Option<String>,
    /// For a face that shows one mode of a modal spell in the mode chooser, that mode's words.
    /// The face is the scan with its rules box covered and these words printed in it
    /// (`frame::mode_over`), as Arena shows each mode of a "Choose two" Command.
    pub mode: Option<String>,
    /// For a card whose card-store layout is `adventure`, the Adventure half drawn in the lower
    /// box alongside the permanent's rules, and which box is active.
    pub adventure: Option<AdventureFace>,
}

impl MatchFace {
    /// Makes a worker input from an image URL and the details the fallback frame prints.
    #[must_use]
    pub fn from_image(
        image: &str,
        name: String,
        colors: Vec<String>,
        text: FaceText,
        plate: Option<Plate>,
        printed_cost: Option<String>,
    ) -> Self {
        let (scan, mut key) = scan_and_key(image);
        key.push_str(&key_suffix(
            &colors,
            &text,
            plate.as_ref(),
            printed_cost.is_some(),
        ));
        Self {
            scan,
            key,
            fallback: None,
            name,
            colors,
            text,
            plate,
            printed_cost,
            printed_type_line: None,
            mode: None,
            adventure: None,
        }
    }

    /// Makes this face show one mode of a modal spell: its scan with `mode`'s words in the rules
    /// box. Each mode is a picture of its own, so both cache keys name the words.
    #[must_use]
    pub fn with_mode(mut self, mode: Option<String>) -> Self {
        if let Some(words) = &mode {
            let suffix = format!("-mode-{:08x}", fnv(words));
            self.key.push_str(&suffix);
            if let Some(fallback) = &mut self.fallback {
                fallback.key.push_str(&suffix);
            }
        }
        self.mode = mode;
        self
    }

    /// Makes this face show its current type line over `printed`, the type line its scan prints,
    /// when an effect changed it. Each type line is a picture of its own, so both cache keys
    /// name it.
    #[must_use]
    pub fn with_printed_type_line(mut self, printed: Option<String>) -> Self {
        if printed.is_some() {
            let suffix = format!("-type-{:08x}", fnv(&self.text.type_line));
            self.key.push_str(&suffix);
            if let Some(fallback) = &mut self.fallback {
                fallback.key.push_str(&suffix);
            }
        }
        self.printed_type_line = printed;
        self
    }

    /// Sets the English fallback scan and cache key for a localized face.
    #[must_use]
    pub fn with_fallback(mut self, english_image: &str) -> Self {
        let (scan, mut key) = scan_and_key(english_image);
        key.push_str(&key_suffix(
            &self.colors,
            &self.text,
            self.plate.as_ref(),
            self.printed_cost.is_some(),
        ));
        self.fallback = Some(FallbackScan { scan, key });
        self
    }

    /// Attaches an Adventure half to this face. The scan is the same for both boxes, so the
    /// cache key does not change.
    #[must_use]
    pub fn with_adventure(mut self, adventure: Option<AdventureFace>) -> Self {
        self.adventure = adventure;
        self
    }

    /// Which box of an Adventure card is active for this face, or `None` for other layouts.
    #[must_use]
    pub fn adventure_box(&self) -> Option<AdventureBox> {
        self.adventure.as_ref().map(|adventure| adventure.active)
    }

    /// Whether this face represents the Adventure spell half of an Adventure card.
    #[must_use]
    pub fn is_adventure_active(&self) -> bool {
        self.adventure_box() == Some(AdventureBox::Adventure)
    }
}

/// Which box of an Adventure card's combined frame is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdventureBox {
    /// The main permanent face.
    Permanent,
    /// The Adventure spell face.
    Adventure,
}

/// The secondary Adventure face drawn in the lower-left box of an Adventure card's full frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdventureFace {
    /// The Adventure spell's name.
    pub name: String,
    /// The Adventure spell's colors (`W`, `U`, `B`, `R`, `G`), which choose the Adventure box's
    /// palette.
    pub colors: Vec<String>,
    /// The Adventure spell's mana cost, type line and rules text.
    pub text: FaceText,
    /// Which box of the combined frame is active for this lookup.
    pub active: AdventureBox,
}

/// Printed details the fallback frame draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FaceText {
    /// The mana cost in `{...}` notation.
    pub mana_cost: Option<String>,
    pub type_line: String,
    /// The rules text, one ability to a line, with symbols in `{...}` notation.
    pub rules: Option<String>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    /// Token frames use a pewter border.
    pub token: bool,
}

/// The ability to print on a plate over a scan or a fallback frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plate {
    /// The face whose picture the plate covers.
    pub source: FaceId,
    /// Whether the plate labels the ability as triggered.
    pub triggered: bool,
    /// Whether the choice button's centered layout is used.
    pub choice: bool,
    /// The paragraph of rules text that says the ability.
    pub rules: String,
}

/// Every face of a match, in [`FaceId`] order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchFaces {
    pub faces: Vec<MatchFace>,
}

impl MatchFaces {
    /// The face with this id.
    #[must_use]
    pub fn get(&self, face: FaceId) -> Option<&MatchFace> {
        self.faces.get(usize::from(face.0))
    }
}

/// The scan path and cache key of the scan at `image`, a URL that `card_records` made: a card
/// face's `https://cards.scryfall.io/large/<side>/<a>/<b>/<id>.jpg`, or the card back's
/// `https://backs.scryfall.io/large/<a>/<b>/<id>.jpg`.
fn scan_and_key(image: &str) -> (String, String) {
    let id = |path: &str| {
        let file = path.rsplit('/').next().unwrap_or(path);
        file.strip_suffix(".jpg").unwrap_or(file).to_owned()
    };
    if let Some(path) = image.strip_prefix(BACKS) {
        return (format!("/backs{path}"), format!("back-{}", id(path)));
    }
    let path = image.strip_prefix(IMAGES).unwrap_or(image);
    let side = path.split('/').nth(2).unwrap_or("front");
    (path.to_owned(), format!("{}-{side}", id(path)))
}

/// Key suffixes shared by a face's primary cache key and its English fallback key.
fn key_suffix(
    colors: &[String],
    text: &FaceText,
    plate: Option<&Plate>,
    cost_over: bool,
) -> String {
    let mut suffix = String::new();
    if cost_over {
        // A scan with a changed cost drawn over its corner is a picture of its own for each
        // cost.
        let cost = text.mana_cost.as_deref().unwrap_or("");
        let _ = write!(suffix, "-cost-{:08x}", fnv(cost));
    }
    if let Some(plate) = plate {
        // A plate face shares its source's scan but is a picture of its own, in the look of
        // its source's frame family. A plate (an ability's English text drawn over a scan) stays
        // English over a localized scan.
        let kind = if plate.triggered { 't' } else { 'a' };
        let family = crate::frame::family(colors, text);
        let _ = write!(suffix, "-plate-{kind}{family}-{:08x}", fnv(&plate.rules));
        if plate.choice {
            suffix.push_str("-choice-cutout");
        }
    }
    suffix
}

/// A 32-bit FNV-1a hash of `text`, which tells plate faces of one scan apart in the compressed
/// cache, so that a changed ability text is drawn again.
fn fnv(text: &str) -> u32 {
    text.bytes().fold(2_166_136_261_u32, |h, byte| {
        (h ^ u32::from(byte)).wrapping_mul(16_777_619)
    })
}
