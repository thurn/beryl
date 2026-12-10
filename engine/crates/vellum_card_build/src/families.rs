//! The keystone families as Rust, from one file per family.
//!
//! A family is a group of cards the fuzzers play together. Each lives
//! in `engine/crates/vellum_card_names/families/<name>.toml`, so adding a family adds one file
//! and two family changes touch no common file. `vellum_card_names`' build script turns the
//! directory into `OUT_DIR/families.rs` ([`families_source`]): the `KEYSTONE_FAMILIES` table and
//! the `keystone_family_tests!` callback for the per-family fuzz tests.
//!
//! A file has these keys, each optional:
//!
//! - `cards`: the family's keystones and partners, which its fuzz decks are dealt from. A family
//!   with cards is in `KEYSTONE_FAMILIES`.
//! - `fuzz-alone`: `false` when no test plays the family's cards alone, because other fuzz
//!   decks play them. A family with cards has such a test by default.
//! - `fuzz-sideboard`: cards each deck of that test has in its sideboard.
//!
//! A file with the table of the removed paired-count gate ([`REMOVED_TABLE`]) fails the build:
//! the champion benchmark (`vellum_bench::lucca`) replaced that gate.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use toml_edit::{Array, DocumentMut, Item, Table};

/// The name of the table that the removed paired-count gate read. Spelled in two parts so that
/// a search for the removed gate finds only what is left of it.
pub const REMOVED_TABLE: &str = concat!("present", "-cost");

/// One family's file, read.
#[derive(Debug, Default, PartialEq)]
pub struct Family {
    /// The file's name without `.toml`.
    pub name: String,
    pub cards: Vec<String>,
    /// Whether a fuzz test plays the family's cards alone: `fuzz-alone`, true by default.
    pub fuzz_alone: bool,
    pub fuzz_sideboard: Vec<String>,
}

/// Every family file in `dir`, sorted by name.
///
/// # Errors
///
/// A file that cannot be read, a family name that is not lowercase words joined by hyphens,
/// or a file whose keys or values are not those the module comment lists.
pub fn read(dir: &Path) -> Result<Vec<Family>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut families = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("{}: not a UTF-8 name", path.display()))?
            .to_string();
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        families.push(parse(&name, &text).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    families.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(families)
}

/// The family `name` from its file's text.
///
/// # Errors
///
/// As [`read`].
pub fn parse(name: &str, text: &str) -> Result<Family, String> {
    let words = name.split('-').all(|w| {
        w.starts_with(|c: char| c.is_ascii_lowercase())
            && w.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    });
    if !words {
        return Err(format!("{name:?} is not lowercase words joined by hyphens"));
    }
    if KEYWORDS.contains(&name) {
        return Err(format!(
            "{name:?} is a Rust keyword, which its test cannot be named"
        ));
    }
    let doc: DocumentMut = text.parse().map_err(|e| format!("{e}"))?;
    let table = doc.as_table();
    if table.contains_key(REMOVED_TABLE) {
        return Err(format!(
            "the `[{REMOVED_TABLE}]` gate was removed: delete the table"
        ));
    }
    known_keys(table, &["cards", "fuzz-alone", "fuzz-sideboard"])?;
    let cards = strings(table.get("cards"), "cards")?;
    let fuzz_alone = match table.get("fuzz-alone") {
        None => true,
        Some(item) => item.as_bool().ok_or("`fuzz-alone` is not true or false")?,
    };
    let fuzz_sideboard = strings(table.get("fuzz-sideboard"), "fuzz-sideboard")?;
    if cards.is_empty() && (table.contains_key("fuzz-alone") || !fuzz_sideboard.is_empty()) {
        return Err("a family with no `cards` has no fuzz test to set".to_string());
    }
    if cards.is_empty() {
        return Err("a family needs `cards`".to_string());
    }
    Ok(Family {
        name: name.to_string(),
        cards,
        fuzz_alone,
        fuzz_sideboard,
    })
}

/// Fails on a key of `table` not in `known`, which is most often a misspelled one.
fn known_keys(table: &Table, known: &[&str]) -> Result<(), String> {
    match table.iter().find(|(key, _)| !known.contains(key)) {
        Some((key, _)) => Err(format!("unknown key `{key}`")),
        None => Ok(()),
    }
}

fn strings(item: Option<&Item>, key: &str) -> Result<Vec<String>, String> {
    match item {
        None => Ok(Vec::new()),
        Some(item) => array_strings(
            item.as_array()
                .ok_or_else(|| format!("`{key}` is not a list"))?,
            key,
        ),
    }
}

fn array_strings(array: &Array, key: &str) -> Result<Vec<String>, String> {
    array
        .iter()
        .map(|v| {
            v.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("`{key}` holds something other than card names"))
        })
        .collect()
}

/// `OUT_DIR/families.rs` for `vellum_card_names`: the families' cards as constants of its
/// `names` module, which `constants` maps each card name to. The table and the callbacks list
/// the families in name order.
///
/// # Errors
///
/// A card with no constant: a misspelled name, or one two cards would spell as one constant.
pub fn families_source(
    families: &[Family],
    constants: &BTreeMap<&str, String>,
) -> Result<String, String> {
    let constant = |family: &str, card: &str, absolute: bool| {
        let c = constants
            .get(card)
            .ok_or_else(|| format!("family {family}: no card named {card:?}"))?;
        Ok::<_, String>(if absolute {
            format!("$crate::names::{c}")
        } else {
            format!("names::{c}")
        })
    };
    let mut out = String::from(
        "// Generated by vellum_card_build from engine/crates/vellum_card_names/families.\n\n\
         /// The keystone families with cards, sorted by name: each its name and its cards.\n\
         pub const KEYSTONE_FAMILIES: &[(&str, &[&str])] = &[\n",
    );
    for f in families.iter().filter(|f| !f.cards.is_empty()) {
        let cards: Vec<String> = f
            .cards
            .iter()
            .map(|c| constant(&f.name, c, false))
            .collect::<Result<_, _>>()?;
        let _ = writeln!(out, "    ({:?}, &[{}]),", f.name, cards.join(", "));
    }
    out.push_str("];\n\n");

    out.push_str(
        "/// Calls `$callback!` with `(test, \"name\", [sideboard cards])` for each keystone\n\
         /// family a fuzz test plays alone, `test` being its name as an identifier.\n\
         #[macro_export]\n\
         macro_rules! keystone_family_tests {\n    ($callback:ident) => {\n        $callback! {\n",
    );
    for f in families
        .iter()
        .filter(|f| !f.cards.is_empty() && f.fuzz_alone)
    {
        let sideboard: Vec<String> = f
            .fuzz_sideboard
            .iter()
            .map(|c| constant(&f.name, c, true))
            .collect::<Result<_, _>>()?;
        let _ = writeln!(
            out,
            "            ({}, {:?}, [{}]),",
            identifier(&f.name),
            f.name,
            sideboard.join(", ")
        );
    }
    out.push_str("        }\n    };\n}\n");
    Ok(out)
}

/// A family's name as a Rust identifier, its hyphens as underscores: the name of its fuzz
/// test.
fn identifier(name: &str) -> String {
    name.replace('-', "_")
}

/// The keywords a family's name could spell: single words, since a name with a hyphen spells
/// an identifier with an underscore.
const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];
