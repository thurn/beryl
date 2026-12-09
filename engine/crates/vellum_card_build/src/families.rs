//! The keystone families as Rust, from one file per family.
//!
//! A family is a group of cards the fuzzers and the present-cost gate play together. Each lives
//! in `engine/crates/vellum_card_names/families/<name>.toml`, so adding a family adds one file
//! and two family changes touch no common file. `vellum_card_names`' build script turns the
//! directory into `OUT_DIR/families.rs` ([`families_source`]): the `KEYSTONE_FAMILIES` table and
//! two `macro_rules!` callbacks, `keystone_family_tests!` for the per-family fuzz tests and
//! `present_cost_families!` for the present-cost benchmark's families. The count gate's tools
//! read the same files for each family's bar (`tools/src/vellum_tools/count_gate.py`).
//!
//! A file has these keys, each optional:
//!
//! - `cards`: the family's keystones and partners, which its fuzz decks are dealt from. A family
//!   with cards is in `KEYSTONE_FAMILIES`.
//! - `fuzz-alone`: `false` when no test plays the family's cards alone, because other fuzz
//!   decks play them. A family with cards has such a test by default.
//! - `fuzz-sideboard`: cards each deck of that test has in its sideboard.
//! - `[present-cost]`: the family's present-cost benchmark: `ratio`, the most its present cost
//!   may be; `swaps`, each `[count, card, replaced]`, `count` copies of `card` in place of as
//!   many of `replaced` in WU Control; `board-groups`, lists of cards a position must have one
//!   of on one player's battlefield; and `limits`, a lower ratio for a verifier by its ID.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use toml_edit::{Array, DocumentMut, Item, Table, Value};

/// One family's file, read.
#[derive(Debug, Default, PartialEq)]
pub struct Family {
    /// The file's name without `.toml`.
    pub name: String,
    pub cards: Vec<String>,
    /// Whether a fuzz test plays the family's cards alone: `fuzz-alone`, true by default.
    pub fuzz_alone: bool,
    pub fuzz_sideboard: Vec<String>,
    pub present_cost: Option<PresentCost>,
}

/// A family's `[present-cost]` table.
#[derive(Debug, PartialEq)]
pub struct PresentCost {
    pub swaps: Vec<(u8, String, String)>,
    pub board_groups: Vec<Vec<String>>,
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
            "{name:?} is a Rust keyword, which its test and benchmark cannot be named"
        ));
    }
    let doc: DocumentMut = text.parse().map_err(|e| format!("{e}"))?;
    let table = doc.as_table();
    known_keys(
        table,
        &["cards", "fuzz-alone", "fuzz-sideboard", "present-cost"],
    )?;
    let cards = strings(table.get("cards"), "cards")?;
    let fuzz_alone = match table.get("fuzz-alone") {
        None => true,
        Some(item) => item.as_bool().ok_or("`fuzz-alone` is not true or false")?,
    };
    let fuzz_sideboard = strings(table.get("fuzz-sideboard"), "fuzz-sideboard")?;
    if cards.is_empty() && (table.contains_key("fuzz-alone") || !fuzz_sideboard.is_empty()) {
        return Err("a family with no `cards` has no fuzz test to set".to_string());
    }
    let present_cost = match table.get("present-cost") {
        None => None,
        Some(item) => Some(present_cost(
            item.as_table().ok_or("`present-cost` is not a table")?,
        )?),
    };
    if cards.is_empty() && present_cost.is_none() {
        return Err("a family needs `cards`, `[present-cost]` or both".to_string());
    }
    Ok(Family {
        name: name.to_string(),
        cards,
        fuzz_alone,
        fuzz_sideboard,
        present_cost,
    })
}

/// A `[present-cost]` table. The ratios are the count gate's to judge; this checks only that
/// they are numbers, so that a typo fails the build rather than the gate.
fn present_cost(table: &Table) -> Result<PresentCost, String> {
    known_keys(table, &["ratio", "swaps", "board-groups", "limits"])?;
    let ratio = |item: Option<&Item>, key: &str| match item.and_then(Item::as_float) {
        Some(r) if r.is_finite() && r > 0.0 => Ok(()),
        _ => Err(format!(
            "`{key}` is not a positive decimal number, such as 1.25"
        )),
    };
    ratio(table.get("ratio"), "present-cost.ratio")?;
    if let Some(limits) = table.get("limits") {
        let limits = limits
            .as_table()
            .ok_or("`present-cost.limits` is not a table")?;
        for (verifier, item) in limits {
            ratio(Some(item), &format!("present-cost.limits.{verifier}"))?;
        }
    }
    let mut swaps = Vec::new();
    for swap in array(table.get("swaps"), "present-cost.swaps")? {
        let swap = swap
            .as_array()
            .filter(|s| s.len() == 3)
            .ok_or("a swap is not `[count, card, replaced]`")?;
        let count = swap
            .get(0)
            .and_then(Value::as_integer)
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&n| n > 0)
            .ok_or("a swap's count is not a number from 1 to 255")?;
        let card = |i: usize| {
            swap.get(i)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or("a swap's card is not a string")
        };
        swaps.push((count, card(1)?, card(2)?));
    }
    let mut board_groups = Vec::new();
    for group in array(table.get("board-groups"), "present-cost.board-groups")? {
        let group = group.as_array().ok_or("a board group is not a list")?;
        board_groups.push(array_strings(group, "present-cost.board-groups")?);
    }
    Ok(PresentCost {
        swaps,
        board_groups,
    })
}

/// Fails on a key of `table` not in `known`, which is most often a misspelled one.
fn known_keys(table: &Table, known: &[&str]) -> Result<(), String> {
    match table.iter().find(|(key, _)| !known.contains(key)) {
        Some((key, _)) => Err(format!("unknown key `{key}`")),
        None => Ok(()),
    }
}

/// The array at `item`, or an empty one where there is none.
fn array<'a>(
    item: Option<&'a Item>,
    key: &str,
) -> Result<Box<dyn Iterator<Item = &'a Value> + 'a>, String> {
    match item {
        None => Ok(Box::new(std::iter::empty())),
        Some(item) => Ok(Box::new(
            item.as_array()
                .ok_or_else(|| format!("`{key}` is not a list"))?
                .iter(),
        )),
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
    out.push_str("        }\n    };\n}\n\n");

    out.push_str(
        "/// Calls `$callback!` with `(id, \"name\", [(count, card, replaced), ...], [[card, ...],\n\
         /// ...])` for each present-cost family: its benchmark ID, its name, its swaps and its\n\
         /// board groups.\n\
         #[macro_export]\n\
         macro_rules! present_cost_families {\n    ($callback:ident) => {\n        $callback! {\n",
    );
    for f in families {
        let Some(p) = &f.present_cost else { continue };
        let mut swaps = Vec::new();
        for (count, card, replaced) in &p.swaps {
            let (card, replaced) = (
                constant(&f.name, card, true)?,
                constant(&f.name, replaced, true)?,
            );
            swaps.push(format!("({count}, {card}, {replaced})"));
        }
        let mut groups = Vec::new();
        for group in &p.board_groups {
            let cards: Vec<String> = group
                .iter()
                .map(|c| constant(&f.name, c, true))
                .collect::<Result<_, _>>()?;
            groups.push(format!("[{}]", cards.join(", ")));
        }
        let _ = writeln!(
            out,
            "            ({}, {:?}, [{}], [{}]),",
            identifier(&f.name),
            f.name,
            swaps.join(", "),
            groups.join(", ")
        );
    }
    out.push_str("        }\n    };\n}\n");
    Ok(out)
}

/// A family's name as a Rust identifier, its hyphens as underscores: the name of its fuzz
/// test and its present-cost benchmark ID, which the count gate's tools spell the same way.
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
