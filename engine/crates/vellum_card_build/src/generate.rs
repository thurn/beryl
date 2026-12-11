//! The sources the build scripts write to `OUT_DIR`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::catalogs::Catalogs;
use crate::complete::{self, Group, Keywords, complete_from_store};
use crate::files::{CardFile, card_files, set_crates};
use crate::names::{camel, constant, constant_of_camel};
use crate::printed::{Subtypes, faces, shape_source, token_face};
use crate::store::{Record, Store};

/// The constants `text` reads from a module: each `<module>::<CONSTANT>`, where `module` is
/// `names::` or `printed::token::`.
fn constants_used<'a>(text: &'a str, module: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices(module) {
        let rest = &text[at + module.len()..];
        let end = rest
            .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
            .unwrap_or(rest.len());
        if end > 0 {
            found.push(&rest[..end]);
        }
    }
    found
}

/// The CamelCase constants `text` reads from a generated type: each `<prefix><Camel>`, where
/// `prefix` is `Card::`, `Printed::` or `Token::` and no letter, digit or underscore comes before
/// it.
pub(crate) fn camels_used<'a>(text: &'a str, prefix: &str) -> Vec<&'a str> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices(prefix) {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':') {
            continue;
        }
        let rest = &text[at + prefix.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        if rest.starts_with(|c: char| c.is_ascii_uppercase()) {
            found.push(&rest[..end]);
        }
    }
    found
}

/// The `names` constant a `Card::<used>` or `Token::<used>` in a file means, checked to spell
/// back to `used`: `name_of` looks the constant up.
fn constant_of_used(
    used: &str,
    prefix: &str,
    name_of: impl Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let spelled = constant_of_camel(used);
    let name = name_of(&spelled).map_err(|e| format!("{prefix}{used}: {e}"))?;
    if camel(&name)? != used {
        return Err(format!(
            "{prefix}{used}: the card store's {name:?} is spelled {prefix}{}",
            camel(&name)?
        ));
    }
    Ok(spelled)
}

/// A generated type's associated constants: `pub struct <ty>;` with a constant for each
/// `(camel, value)`, which CamelCase lets card files write like an enum's variants.
fn associated_source(
    doc: &str,
    ty: &str,
    value_type: &str,
    constants: &[(String, String)],
) -> String {
    let mut out = format!(
        "{doc}
#[derive(Clone, Copy, Debug)]
pub struct {ty};

         #[allow(non_upper_case_globals)]
impl {ty} {{
"
    );
    for (camel, value) in constants {
        writeln!(out, "    pub const {camel}: {value_type} = {value};").unwrap();
    }
    out.push_str(
        "}
",
    );
    out
}

/// The builder calls that would type a printed characteristic of a face in a card file, which
/// its `printed` constant holds instead.
const TYPED: [&str; 9] = [
    ".cost(",
    ".supertypes(",
    ".types(",
    ".subtypes(",
    ".colors(",
    ".power_toughness(",
    ".loyalty(",
    ".defense(",
    ".named(",
];

/// The first printed characteristic `text`, a card file or a shared module, types by hand.
pub fn typed_characteristic(text: &str) -> Option<&'static str> {
    TYPED.into_iter().find(|call| text.contains(call))
}

/// The start of a shared module's line naming a card whose linked token printings it uses
/// ([`Printed::file`]).
const TOKENS_MADE_BY: &str = "// Token printings as made by:";

/// What a crate's card files and shared modules start their faces from: the faces of the
/// crate's own cards, by name, and the tokens they define.
pub struct Printed<'a> {
    pub store: &'a Store,
    pub subtypes: &'a Subtypes,
    /// The `(constant, camel, source)` of each face, in order.
    faces: Vec<(String, String, String)>,
    /// The source of each non-single shape, keyed by the name of its front face.
    shapes: Vec<(String, String)>,
    /// The tokens the crate's cards make, as their records link them.
    links: Vec<vellum_card_store::TokenLink>,
    /// The `printed::token::` constants its files use.
    tokens: Vec<String>,
}

impl<'a> Printed<'a> {
    pub fn new(store: &'a Store, subtypes: &'a Subtypes) -> Self {
        Self {
            store,
            subtypes,
            faces: Vec::new(),
            shapes: Vec::new(),
            links: Vec::new(),
            tokens: Vec::new(),
        }
    }

    /// Adds the faces of `record`, a card with a file in the crate, and the tokens it makes.
    fn card(&mut self, record: &Record) -> Result<(), String> {
        if let Some(shape) = shape_source(record) {
            let front = record
                .faces
                .first()
                .ok_or_else(|| format!("{} has no faces", record.name))?;
            self.shapes.push((camel(&front.name)?, shape));
        }
        for (name, source) in faces(record, self.subtypes)? {
            let spelled = constant(&name)?;
            if self.faces.iter().any(|(c, _, _)| *c == spelled) {
                return Err(format!("two faces of this crate give printed::{spelled}"));
            }
            self.faces.push((spelled, camel(&name)?, source));
        }
        self.links.extend(record.tokens.iter().cloned());
        Ok(())
    }

    /// Reads a file of the crate: refuses a typed characteristic and notes the tokens it
    /// uses. A shared module whose token has printings that differ chooses one with a line
    /// `// Token printings as made by: <card name>`, which takes the tokens that card's record
    /// links, as a card file's own record does.
    fn file(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if let Some(call) = typed_characteristic(text) {
            return Err(format!(
                "{}: a printed characteristic is typed by hand ({call}...): the face starts \
                 from its `printed::` constant, which the card store generates",
                path.display()
            ));
        }
        for line in text.lines() {
            if let Some(name) = line.trim().strip_prefix(TOKENS_MADE_BY) {
                let record = self
                    .store
                    .card(name.trim())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                self.links.extend(record.tokens.iter().cloned());
            }
        }
        for used in constants_used(text, "printed::token::") {
            if !self.tokens.iter().any(|t| t == used) {
                self.tokens.push(used.to_string());
            }
        }
        for used in camels_used(text, "Token::") {
            let spelled = constant_of_used(used, "Token::", |c| {
                self.store
                    .tokens_by_constant(c)
                    .map(|(name, _)| name.to_string())
            })
            .map_err(|e| format!("{}: {e}", path.display()))?;
            if !self.tokens.contains(&spelled) {
                self.tokens.push(spelled);
            }
        }
        Ok(())
    }

    /// The source of the token `printed::token::<spelled>`, and of its back face if it
    /// transforms: the one record a card of the crate links, or the store's records of that
    /// name, which must agree.
    fn token(&self, spelled: &str) -> Result<(String, Option<String>), String> {
        let (name, records) = self.store.tokens_by_constant(spelled)?;
        let linked: Vec<&Record> = records
            .iter()
            .filter(|r| {
                self.links
                    .iter()
                    .any(|l| l.name == name && l.scryfall_id == r.scryfall_id)
            })
            .collect();
        let chosen = if linked.is_empty() {
            records.iter().collect()
        } else {
            linked
        };
        let mut sources = Vec::new();
        for record in chosen {
            sources.push(token_face(record, name, self.subtypes)?);
        }
        sources.sort_unstable();
        sources.dedup();
        match &sources[..] {
            [source] => Ok(source.clone()),
            [] => Err(format!("{name}: no record in the card store")),
            _ => Err(format!(
                "printed::token::{spelled}: the store's printings of {name} differ; a card \
                 of this crate must make it to choose one"
            )),
        }
    }

    /// The `printed` module.
    fn source(&self) -> Result<String, String> {
        let mut out = String::from(
            "/// The printed characteristics of this crate's cards' faces and of the tokens its \
             files\n/// define, generated from the card store: where each face starts.\n\
             pub mod printed {\n",
        );
        for (spelled, _, source) in &self.faces {
            writeln!(
                out,
                "    pub const {spelled}: vellum_card::Face = {source};"
            )
            .unwrap();
        }
        out.push_str("    pub mod token {\n");
        let (mut tokens, mut backs) = (Vec::new(), Vec::new());
        for spelled in &self.tokens {
            let (source, back) = self.token(spelled)?;
            writeln!(
                out,
                "        pub const {spelled}: vellum_card::Face = {source};"
            )
            .unwrap();
            let (name, _) = self.store.tokens_by_constant(spelled)?;
            tokens.push((camel(name)?, format!("printed::token::{spelled}")));
            if let Some(back) = back {
                writeln!(
                    out,
                    "        pub const {spelled}_BACK: vellum_card::Face = {back};"
                )
                .unwrap();
                backs.push((camel(name)?, format!("printed::token::{spelled}_BACK")));
            }
        }
        out.push_str("    }\n}\n\n");
        let faces: Vec<(String, String)> = self
            .faces
            .iter()
            .map(|(spelled, camel, _)| (camel.clone(), format!("printed::{spelled}")))
            .collect();
        out.push_str(&associated_source(
            "/// Each face's printed characteristics, as `Printed::CardName`: where a\n\
             /// card file starts the face.",
            "Printed",
            "vellum_card::Face",
            &faces,
        ));
        out.push('\n');
        out.push_str(&associated_source(
            "/// Each card's shape where it differs from the default of one face.",
            "PrintedShape",
            "vellum_card::definition::Shape",
            &self.shapes,
        ));
        out.push('\n');
        out.push_str(&associated_source(
            "/// The printed characteristics of the tokens this crate's files define, as\n\
             /// `Token::Clue`.",
            "Token",
            "vellum_card::Face",
            &tokens,
        ));
        out.push('\n');
        out.push_str(&associated_source(
            "/// The back faces of the transforming double-faced tokens this crate's files define,\n\
             /// as `TokenBack::IncubatorToken`, the face `Token::IncubatorToken` transforms into.",
            "TokenBack",
            "vellum_card::Face",
            &backs,
        ));
        Ok(out)
    }
}

/// A `names` module's constants, in order.
fn constants_source(constants: &BTreeMap<String, String>, indent: &str) -> String {
    let mut out = String::new();
    for (constant, name) in constants {
        writeln!(out, "{indent}pub const {constant}: &str = {name:?};").unwrap();
    }
    out
}

/// Whether a card file declares a scenario module on its own line.
fn has_scenarios(text: &str) -> bool {
    text.lines().any(|line| {
        line.split_once('{').is_some_and(|(declaration, _)| {
            declaration
                .split_whitespace()
                .eq(["pub", "mod", "scenarios"])
        })
    })
}

/// A set crate's source: the shared modules its files reach by `crate::`, the constants they
/// use, a module for each set directory with one for each file in it, and the crate's tables
/// in the files' order. `from_out` is the crate's directory as the written file reaches it, a
/// relative path so that a target directory copied to another checkout compiles that
/// checkout's files.
///
/// The tables are statics, not consts. Rust evaluates a const again in every crate that reads
/// it, so with const tables the registry evaluated every card's scenarios a second time, on one
/// thread after all the set crates had finished: at 50,000 cards that was 85 s and 5.9 GiB of a
/// 145 s cold check (the scale rehearsal, `just scale`). A static is evaluated once, in its own
/// crate, and the registry reads it.
///
/// It also writes `STORE_CARDS`: a definition for each card first printed in one of `group`'s
/// sets that is complete from the store and has no file ([`complete`]), in a module `store`.
///
/// # Errors
///
/// When a file is no card of its set in the store, uses a constant that spells no card or
/// token, or types a printed characteristic, or a face's characteristics are none the engine
/// can hold.
pub fn set_crate_source(
    crate_dir: &Path,
    from_out: &str,
    group: &Group,
    printed: &mut Printed,
) -> Result<String, String> {
    set_crate_source_for_files(&card_files(crate_dir), from_out, group, printed)
}

fn set_crate_source_for_files(
    files: &[CardFile],
    from_out: &str,
    group: &Group,
    printed: &mut Printed,
) -> Result<String, String> {
    let store = printed.store;
    // This crate's own cards' names, and the other cards' names its files use.
    let mut constants = BTreeMap::new();
    let mut used_names = BTreeMap::new();
    let mut tree = String::new();
    let mut cards = String::new();
    let mut scenarios = String::new();
    let mut open: Option<&str> = None;
    let mut written = Vec::new();
    // The `Card` constants: the files' own cards, then every other card they name.
    let mut card_names: Vec<(String, String)> = Vec::new();
    for file in files {
        let name = store.in_set(&file.set, &file.module)?;
        written.push(name);
        let own = constant(name)?;
        let text = std::fs::read_to_string(&file.path)
            .map_err(|e| format!("{}: {e}", file.path.display()))?;
        printed.card(&store.card(name)?)?;
        printed.file(&file.path, &text)?;
        for used in constants_used(&text, "names::") {
            if !used_names.contains_key(used) {
                let named = store
                    .by_constant(used)
                    .map_err(|e| format!("{}: {e}", file.path.display()))?;
                used_names.insert(used.to_string(), named.to_string());
            }
        }
        for used in camels_used(&text, "Card::") {
            let spelled =
                constant_of_used(used, "Card::", |c| store.by_constant(c).map(str::to_string))
                    .map_err(|e| format!("{}: {e}", file.path.display()))?;
            if let std::collections::btree_map::Entry::Vacant(entry) = used_names.entry(spelled) {
                let named = store.by_constant(entry.key())?;
                entry.insert(named.to_string());
            }
        }
        if open != Some(&file.set) {
            if open.is_some() {
                tree.push_str("}\n");
            }
            // An inline module's path is the directory its file modules are read from.
            writeln!(tree, "#[path = {:?}]", format!("{from_out}/{}", file.set)).unwrap();
            writeln!(tree, "pub mod {} {{", file.set).unwrap();
            open = Some(&file.set);
        }
        let (set, module) = (&file.set, &file.module);
        writeln!(tree, "    pub mod {module};").unwrap();
        writeln!(cards, "    &{set}::{module}::CARD,").unwrap();
        let cases = if has_scenarios(&text) {
            format!("{set}::{module}::scenarios::SCENARIOS")
        } else {
            "&[]".to_owned()
        };
        writeln!(scenarios, "    (names::{own}, {cases}),").unwrap();
        card_names.push((camel(name)?, format!("names::{own}")));
        constants.insert(own, name.to_string());
    }
    if open.is_some() {
        tree.push_str("}\n");
    }
    let (from_store, store_cards) = store_cards(group, &written, &mut constants, printed)?;
    for (spelled, name) in &used_names {
        let value = format!("names::{spelled}");
        if !card_names.iter().any(|(_, v)| *v == value) {
            card_names.push((camel(name)?, value));
        }
    }
    used_names.retain(|constant, _| !constants.contains_key(constant));
    let card_type = associated_source(
        "/// The card names this crate's files use, as `Card::CardName`: its own cards' and\n\
         /// the other cards' its files name.",
        "Card",
        "&str",
        &card_names,
    );
    Ok(format!(
        "// Generated by vellum_card_build from this crate's directories and the card store.\n\n\
         pub use vellum_card_shared::{{Prop, designations, props, tokens}};\n\n\
         /// What a card file uses, `use crate::prelude::*;`: the vocabulary, this crate's\n\
         /// names and printed faces, and with the `scenarios` feature the scenario builder.\n\
         pub mod prelude {{\n    \
         pub use super::{{Card, Printed, PrintedShape, Prop, Token, TokenBack}};\n    \
         pub use vellum_card::prelude::*;\n    \
         #[cfg(feature = \"scenarios\")]\n    \
         pub use vellum_scenario_types::prelude::*;\n}}\n\n\
         /// The names of this crate's cards: those with a file and those complete from the card\n\
         /// store. Each card is first printed in one set, so no two set crates share a name, and\n\
         /// the registry re-exports every set crate's as `vellum_cards::names`.\n\
         pub mod own_names {{\n{}}}\n\n\
         /// The names this crate's files use: its own cards' and the other cards' they name.\n\
         pub mod names {{\n    pub use super::own_names::*;\n{}}}\n\n\
         {card_type}\n\
         {}\n\
         {tree}\n\
         /// This crate's cards, by set and file.\n\
         pub static CARDS: [&vellum_card::CardDef; {count}] = [\n{cards}];\n\n\
         /// Each card's scenarios, by its name, in the order of `CARDS`.\n\
         #[cfg(feature = \"scenarios\")]\n\
         pub static SCENARIOS: [(&str, &[vellum_scenario_types::Scenario]); {count}] = [\n{scenarios}];\n\n\
         {from_store}\
         /// The cards of this crate's sets complete from the card store, which have no file.\n\
         pub static STORE_CARDS: [&vellum_card::CardDef; {store_count}] = [\n{store_cards}];\n",
        constants_source(&constants, "    "),
        constants_source(&used_names, "    "),
        printed.source()?,
        count = files.len(),
        store_count = store_cards.lines().count(),
    ))
}

/// The `store` module of a set crate and the entries of its `STORE_CARDS`: a definition for
/// each card of `group`'s sets complete from the store that is not among `written`, the cards
/// with files. Adds each card's name to `constants` and its face to `printed`.
fn store_cards(
    group: &Group,
    written: &[&str],
    constants: &mut BTreeMap<String, String>,
    printed: &mut Printed,
) -> Result<(String, String), String> {
    let store = printed.store;
    let (mut statics, mut table) = (String::new(), String::new());
    for name in store.first_printed_in(group.sets) {
        if written.contains(&name) {
            continue;
        }
        let record = store.card(name)?;
        // A face the engine cannot hold, such as a power that is no number, needs a file.
        let Some(keywords) = complete_from_store(&record, group.keywords)
            .filter(|_| faces(&record, printed.subtypes).is_ok())
        else {
            continue;
        };
        let own = constant(name)?;
        printed.card(&record)?;
        constants.insert(own.clone(), name.to_string());
        let face = complete::face_source(&own, &keywords);
        writeln!(
            statics,
            "    pub static {own}: vellum_card::CardDef = vellum_card::card(names::{own}, &[{face}]);"
        )
        .unwrap();
        writeln!(table, "    &store::{own},").unwrap();
    }
    if statics.is_empty() {
        return Ok((String::new(), table));
    }
    let module = format!(
        "/// The definitions of the cards of this crate's sets complete from the card store: each\n\
         /// its printed face with its keywords (`vellum_card_build`'s `complete`).\n\
         pub mod store {{\n    use super::{{names, printed}};\n\n{statics}}}\n\n"
    );
    Ok((module, table))
}

/// The shared crate's `printed` module: the tokens its modules in `dir` define.
///
/// # Errors
///
/// As [`Printed`]: a typed characteristic, or a token the store cannot settle.
pub fn shared_source(dir: &Path, printed: &mut Printed) -> Result<String, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    paths.sort();
    for path in paths {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        printed.file(&path, &text)?;
    }
    printed.source()
}

/// The registry's tables: their parts, one per set crate of `cards_dir`, in the crates' order.
pub fn registry_source(cards_dir: &Path) -> String {
    let crates = set_crates(cards_dir);
    let list = |table: &str| -> String {
        let mut out = String::new();
        for (name, _) in &crates {
            writeln!(out, "    &{name}::{table},").unwrap();
        }
        out
    };
    format!(
        "// Generated by vellum_card_build from the set crates under engine/cards.\n\n\
         /// Each set crate's cards, in the crates' order.\n\
         const SET_CARDS: &[&[&vellum_card::CardDef]] = &[\n{}];\n\n\
         /// Each set crate's scenarios by card name, in the crates' order.\n\
         #[cfg(feature = \"scenarios\")]\n\
         const SET_SCENARIOS: &[&[(&str, &[vellum_scenario_types::Scenario])]] = &[\n{}];\n\n\
         /// Each set crate's cards complete from the card store, in the crates' order.\n\
         const SET_STORE_CARDS: &[&[&vellum_card::CardDef]] = &[\n{}];\n",
        list("CARDS"),
        list("SCENARIOS"),
        list("STORE_CARDS"),
    )
}

/// `vellum_card_names`' `names` module: a constant for each name the card store answers to, a
/// card's own or an alias such as a double-faced card's front face, as a card file's own
/// constant spells it. A constant two names would share is left out, as
/// [`Store::by_constant`] refuses it.
///
/// It names every card in the store rather than only those with a file, because the module
/// must not change when a card file does. Cargo reruns a build script when a file it watches
/// changes and then recompiles every crate that depends on that crate, even when the script
/// writes the same source again. Listing the card files would make this crate watch
/// `engine/cards`, so a comment edit in one card file would recompile the search, the session
/// and every crate above them. The store changes only when `just cards` rebuilds it.
pub fn names_source(store: &Store) -> String {
    let constants: BTreeMap<String, String> = store
        .unambiguous()
        .map(|(module, name)| (module.to_ascii_uppercase(), name.to_string()))
        .collect();
    let mut out = String::from("// Generated by vellum_card_build from the card store.\n\n");
    out.push_str(&constants_source(&constants, ""));
    out
}

/// A path of the environment Cargo gives a build script.
pub(crate) fn env_path(variable: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set")))
}

/// Writes `source` to `OUT_DIR/<file>`, or fails the build with the error.
pub(crate) fn write_out(file: &str, source: Result<String, String>) {
    let source = source.unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(env_path("OUT_DIR").join(file), source).expect("OUT_DIR is writable");
}

/// `to` as a path from the directory `from`, with `/` between its parts; `to` itself where
/// they share no root, as on two drives. Both are resolved first: the compiler follows the
/// `..` of the result through the real directories, so a link on the way would mislead it.
pub(crate) fn relative(from: &Path, to: &Path) -> String {
    let resolved = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let (from, to) = (resolved(from), resolved(to));
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return to.iter().collect::<PathBuf>().display().to_string();
    }
    let up = std::iter::repeat_n("..".to_string(), from.len() - shared);
    let down = to[shared..]
        .iter()
        .map(|part| part.as_os_str().to_string_lossy().into_owned());
    up.chain(down).collect::<Vec<_>>().join("/")
}

/// The repository's root and its card store, from a crate two directories under `engine/`,
/// telling Cargo to run the script again when the store changes. Cargo keeps a relative path
/// by the crate's directory, so a target directory copied to another checkout watches that
/// checkout's files.
fn repository(manifest_dir: &Path) -> (PathBuf, Result<Store, String>) {
    let root = manifest_dir.join("../../..");
    println!("cargo:rerun-if-changed=../../../data/card-store.tsv");
    let store = Store::read(&root.join("data/card-store.tsv"));
    (root, store)
}

/// The subtypes the engine has, from the catalogs under `root`, telling Cargo to run the
/// script again when they change.
fn subtypes(root: &Path) -> Result<Subtypes, String> {
    Ok(Subtypes::of_catalogs(&Catalogs::read(root)?))
}

/// A set crate's whole build script: writes `OUT_DIR/cards.rs`, which the crate's `lib.rs`
/// includes, and runs again when anything in the crate changes.
///
/// # Panics
///
/// With what is wrong, failing the build: [`set_crate_source`]'s errors.
pub fn set_crate() {
    let crate_dir = env_path("CARGO_MANIFEST_DIR");
    // The directory scan finds new files, but a reused build can miss removals when
    // the remaining files are all older than its output. Watch each emitted module's
    // source as well, so its absence invalidates the script. Use paths relative to
    // the manifest so the watches work when the target directory is copied.
    println!("cargo:rerun-if-changed=.");
    let files = card_files(&crate_dir);
    for file in &files {
        println!("cargo:rerun-if-changed={}/{}.rs", file.set, file.module);
    }
    println!("cargo:rerun-if-changed=../../../data/set-groups.json");
    let (root, store) = repository(&crate_dir);
    let from_out = relative(&env_path("OUT_DIR"), &crate_dir);
    let name = crate_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = store.and_then(|store| {
        let subtypes = subtypes(&root)?;
        let groups = root.join("data/set-groups.json");
        let groups =
            std::fs::read_to_string(&groups).map_err(|e| format!("{}: {e}", groups.display()))?;
        let sets = complete::group_sets(&groups, &name)?;
        let keywords = Keywords::read(&root)?;
        let group = Group {
            sets: &sets,
            keywords: &keywords,
        };
        set_crate_source_for_files(
            &files,
            &from_out,
            &group,
            &mut Printed::new(&store, &subtypes),
        )
    });
    write_out("cards.rs", source);
}

/// The shared crate's whole build script: writes `OUT_DIR/printed.rs`, the printed
/// characteristics of the tokens its modules define.
///
/// # Panics
///
/// With what is wrong, failing the build: [`shared_source`]'s errors.
pub fn shared() {
    let crate_dir = env_path("CARGO_MANIFEST_DIR");
    println!("cargo:rerun-if-changed=src");
    let (root, store) = repository(&crate_dir);
    let source = store.and_then(|store| {
        let subtypes = subtypes(&root)?;
        shared_source(&crate_dir.join("src"), &mut Printed::new(&store, &subtypes))
    });
    write_out("printed.rs", source);
}

/// The registry's whole build script: writes `OUT_DIR/tables.rs`, and `OUT_DIR/combos.rs` from
/// the crate's `src/combos/` ([`combos_source`](crate::combos::combos_source)), and runs again
/// when a set crate is added or the crate's own sources change. No edit to a card file reruns it.
///
/// # Panics
///
/// When a set crate is one that the registry's manifest does not depend on with its
/// `scenarios` feature passed on, the one list Cargo makes a person keep.
pub fn registry() {
    let manifest_dir = env_path("CARGO_MANIFEST_DIR");
    let cards_dir = manifest_dir.join("../../cards");
    // A new set crate is a new workspace member, which Cargo writes into the lock file before it
    // builds. Watching `engine/cards` instead would make Cargo look at every card file's time
    // before every build, 50,000 of them in the scale rehearsal (`just scale`).
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).expect("a manifest");
    for (name, _) in set_crates(&cards_dir) {
        assert!(
            manifest.contains(&format!("\n{name} = "))
                && manifest.contains(&format!("\"{name}/scenarios\"")),
            "engine/cards/{name} is a new set crate: add it to the dependencies of vellum_cards' \
             Cargo.toml and to its `scenarios` feature"
        );
    }
    write_out("tables.rs", Ok(registry_source(&cards_dir)));
    // Cargo scans a watched directory for any change. Watching `src` rather than `src/combos`
    // costs nothing, since any change there recompiles the crate anyway, and works before the
    // first combo file makes the directory exist.
    println!("cargo:rerun-if-changed=src");
    let out_dir = env_path("OUT_DIR");
    let combos = crate::combos::combos_source(&manifest_dir.join("src/combos"), &out_dir);
    write_out("combos.rs", combos);
}

/// `vellum_card_names`' whole build script: writes `OUT_DIR/names.rs` ([`names_source`]) and
/// `OUT_DIR/families.rs` from the crate's `families` directory
/// ([`families_source`](crate::families::families_source)), and runs again only when the card
/// store or a family's file changes.
///
/// # Panics
///
/// When the store or a family's file cannot be read, or a family names a card with no constant.
pub fn card_names() {
    let crate_dir = env_path("CARGO_MANIFEST_DIR");
    let (_, store) = repository(&crate_dir);
    let store = store.unwrap_or_else(|error| panic!("{error}"));
    write_out("names.rs", Ok(names_source(&store)));
    // Cargo scans a watched directory for any change, so a new family's file reruns this.
    println!("cargo:rerun-if-changed=families");
    let constants: BTreeMap<&str, String> = store
        .unambiguous()
        .map(|(module, name)| (name, module.to_ascii_uppercase()))
        .collect();
    let families = crate::families::read(&crate_dir.join("families"))
        .and_then(|families| crate::families::families_source(&families, &constants));
    write_out("families.rs", families);
}
