//! The card store, `data/card-store.tsv`: a record for every card in the pool and every token
//! or emblem a pool card makes, which `just cards` writes from Scryfall's bulk data. The
//! format's specification is the header of `tools/src/vellum_tools/card_store.py`; in short,
//! lines of `<key>\t<json>` sorted by their bytes, keys `card:<name>`, `token:<name>` and `printing:<set>/<number>`, and
//! alias values (`{"alias", "scryfall_id"}`) that send a face's name to its card's record.
//!
//! [`STORE`] reads either the file loaded once via [`load`] or, when the `embedded` feature is
//! enabled, the committed `data/card-store.tsv` compiled into the binary. The static desktop app,
//! the phone apps, `vellum_cli` and the tests enable `embedded`; the desktop library turns it off
//! and loads `card-store.tsv` from its version folder at startup. A lookup binary-searches the
//! bytes: it probes about log2 of the store's size in lines and parses only the records it
//! returns. Name search uses a separate lowercase index, built on first use.

use std::ops::Deref;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

use serde::Deserialize;

pub mod facts;

mod color;
pub use color::{Color, ColorSet};

mod search;
use search::NameIndex;

#[cfg(feature = "embedded")]
const EMBEDDED_BYTES: &[u8] = include_bytes!("../../../../data/card-store.tsv");

static BYTES: OnceLock<&'static [u8]> = OnceLock::new();
static STORE_NAMES: LazyLock<NameIndex<'static>> = LazyLock::new(|| NameIndex::new(store_bytes()));
static GLOBAL_STORE: LazyLock<Store<'static>> = LazyLock::new(|| Store {
    bytes: store_bytes(),
    names: Some(&STORE_NAMES),
});

/// Loads the card store from `path` into process memory for [`STORE`].
///
/// Must be called at most once, before any thread reads [`STORE`]. Returns an error if the store
/// has already been initialized or if `path` cannot be read.
pub fn load(path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    if BYTES.get().is_some() {
        return Err("the card store is already loaded".to_owned());
    }
    let bytes = std::fs::read(path)
        .map_err(|error| format!("could not read card store {}: {error}", path.display()))?;
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    if BYTES.set(leaked).is_err() {
        return Err("the card store is already loaded".to_owned());
    }
    Ok(())
}

/// Whether the process's card store bytes have already been initialized, either by [`load`] or by
/// reading [`STORE`] with the `embedded` feature enabled.
pub fn is_loaded() -> bool {
    BYTES.get().is_some()
}

fn store_bytes() -> &'static [u8] {
    #[cfg(feature = "embedded")]
    {
        BYTES.get_or_init(|| EMBEDDED_BYTES)
    }
    #[cfg(not(feature = "embedded"))]
    {
        BYTES
            .get()
            .copied()
            .expect("the card store has not been loaded; call vellum_card_store::load first")
    }
}

/// Handle to the process's card store, dereferencing to [`Store`] over the bytes loaded by
/// [`load`] or compiled in under the `embedded` feature.
#[derive(Clone, Copy, Debug)]
pub struct GlobalStore;

impl Deref for GlobalStore {
    type Target = Store<'static>;

    fn deref(&self) -> &Self::Target {
        &GLOBAL_STORE
    }
}

/// The process's card store.
pub static STORE: GlobalStore = GlobalStore;

/// A card store's bytes.
#[derive(Clone, Copy, Debug)]
pub struct Store<'a> {
    bytes: &'a [u8],
    names: Option<&'a LazyLock<NameIndex<'a>>>,
}

/// A card, token or emblem: the printing shown and its faces' characteristics.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Record {
    pub name: String,
    pub oracle_id: String,
    pub scryfall_id: String,
    pub set: String,
    pub collector_number: String,
    /// A card's first printing's set code and release date (`YYYY-MM-DD`), which place its
    /// file; none for a token.
    pub first_set: Option<String>,
    pub first_released: Option<String>,
    pub layout: String,
    #[serde(default)]
    pub rarity: String,
    /// For a meld component, the names of its partner and the result.
    pub meld: Option<Meld>,
    #[serde(default)]
    pub artist: String,
    /// The image of its back; none for a card whose back is its other face.
    pub card_back_id: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// The card's color identity as Scryfall's color letters (`W`, `U`, `B`, `R`, `G`); read it
    /// through [`Record::color_identity`].
    #[serde(default)]
    pub color_identity: Vec<String>,
    /// The tokens and emblems a card makes, each the key and Scryfall id of its record.
    #[serde(default)]
    pub tokens: Vec<TokenLink>,
    pub faces: Vec<Face>,
}

impl Record {
    /// The card's color identity.
    ///
    /// CR 903.4: "The color identity of a card is the color or colors of any mana symbols in that
    /// card's mana cost or rules text, plus any colors defined by its characteristic-defining
    /// abilities (see rule 604.3) or color indicator (see rule 204)." Scryfall computes it, and
    /// the store keeps it for the whole card, so a card with several faces has one identity.
    /// CR 903.4d: "The back face of a double-faced card (see rule 712) is included when
    /// determining a card's color identity."
    #[must_use]
    pub fn color_identity(&self) -> ColorSet {
        self.color_identity
            .iter()
            .filter_map(|letter| Color::from_letter(letter))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Meld {
    pub with: String,
    pub into: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TokenLink {
    pub name: String,
    pub scryfall_id: String,
}

/// A face's characteristics, each present when Scryfall gives it, and the side of the printing
/// its image is on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Face {
    pub name: String,
    pub mana_cost: Option<String>,
    #[serde(default)]
    pub type_line: String,
    pub oracle_text: Option<String>,
    #[serde(default)]
    pub colors: Vec<String>,
    pub color_indicator: Option<Vec<String>>,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub defense: Option<String>,
    pub side: Side,
}

/// The side of a printing a face's image is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Front,
    Back,
}

impl Side {
    /// Its name in a Scryfall image path.
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Front => "front",
            Side::Back => "back",
        }
    }
}

/// A value in the store: a record, or another key's record answering this key too.
#[derive(Deserialize)]
#[serde(untagged)]
enum Value {
    Alias { alias: String, scryfall_id: String },
    Record(Box<Record>),
}

#[derive(Clone, Copy)]
enum Kind {
    Card,
    Token,
    Printing,
}

impl Kind {
    fn key(self, name: &str) -> String {
        match self {
            Kind::Card => format!("card:{name}"),
            Kind::Token => format!("token:{name}"),
            Kind::Printing => format!("printing:{name}"),
        }
    }
}

impl<'a> Store<'a> {
    /// A store over `bytes`, which are read only when looked up.
    pub const fn new(bytes: &'a [u8]) -> Store<'a> {
        Store { bytes, names: None }
    }

    /// The card named `name`, or with a face of that name.
    pub fn card(&self, name: &str) -> Option<Record> {
        self.records(Kind::Card, name).into_iter().next()
    }

    /// The record of the printing of set `set` with `collector_number` that a deck shows
    /// (`data/deck-printings.csv`), under the key `printing:<set>/<collector_number>`.
    pub fn printing(&self, set: &str, collector_number: &str) -> Option<Record> {
        self.records(Kind::Printing, &format!("{set}/{collector_number}"))
            .into_iter()
            .next()
    }

    /// Finds the exact token or emblem printing named by a card's token link.
    pub fn token_printing(&self, name: &str, scryfall_id: &str) -> Option<Record> {
        self.tokens(name)
            .into_iter()
            .find(|printing| printing.scryfall_id == scryfall_id)
    }

    /// The tokens and emblems named `name`, each printing the store has, in its order.
    pub fn tokens(&self, name: &str) -> Vec<Record> {
        self.records(Kind::Token, name)
    }

    fn records(&self, kind: Kind, name: &str) -> Vec<Record> {
        let mut out = Vec::new();
        for value in self.values(&kind.key(name)).0 {
            match parse(value) {
                Value::Record(record) => out.push(*record),
                Value::Alias { alias, scryfall_id } => out.extend(
                    self.values(&kind.key(&alias))
                        .0
                        .into_iter()
                        .filter_map(|v| match parse(v) {
                            Value::Record(r) if r.scryfall_id == scryfall_id => Some(*r),
                            _ => None,
                        }),
                ),
            }
        }
        out
    }

    /// The values under `key`, and how many lines the search probed to find them.
    fn values(&self, key: &str) -> (Vec<&'a str>, usize) {
        let target = key.as_bytes();
        let (mut low, mut high, mut probes) = (0, self.bytes.len(), 0);
        // The least offset whose next line's key is at or past the target.
        while low < high {
            let middle = low + (high - low) / 2;
            let start = self.line_from(middle);
            probes += 1;
            if start < self.bytes.len() && self.key_at(start) < target {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let mut start = self.line_from(low);
        let mut out = Vec::new();
        while start < self.bytes.len() && self.key_at(start) == target {
            let end = self.line_end(start);
            let value = &self.bytes[start + target.len() + 1..end];
            out.push(std::str::from_utf8(value).expect("the card store is UTF-8"));
            start = end + 1;
        }
        (out, probes)
    }

    /// The offset of the first line starting at or after `offset`.
    fn line_from(&self, offset: usize) -> usize {
        if offset == 0 {
            0
        } else {
            (self.line_end(offset - 1) + 1).min(self.bytes.len())
        }
    }

    /// The offset of the newline ending the line through `offset`, or the store's end.
    fn line_end(&self, offset: usize) -> usize {
        self.bytes[offset..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(self.bytes.len(), |i| offset + i)
    }

    /// The key of the line starting at `start`.
    fn key_at(&self, start: usize) -> &'a [u8] {
        let rest = &self.bytes[start..];
        let end = rest
            .iter()
            .position(|&b| b == b'\t' || b == b'\n')
            .unwrap_or(rest.len());
        &rest[..end]
    }
}

fn parse(value: &str) -> Value {
    serde_json::from_str(value).expect("a card store value is a record or an alias")
}

#[cfg(test)]
mod tests;
