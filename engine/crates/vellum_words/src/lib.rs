//! The formatter: turns a `Msg` into text in one locale, from the Fluent files in
//! `data/words/`, and does the locale's sorting, case changes, numbers, lists and possessives.
//! The client, the command-line tools and tests share one `Words`, which is cheap to clone.
//!
//! English is compiled in (`Words::english`). Another locale's files are read from a folder at
//! run time (`Words::load_folder`), with English as the fallback for a message the locale's
//! files lack. Nothing outside this crate formats a message, sorts names for a player, changes
//! the case of text a player reads, writes a number, joins a list or forms a possessive.
//!
//! When this crate was created, using it added 1.04 MB to a stripped release binary on macOS
//! (arm64), with Fluent and the ICU4X data for the six locales.

mod bundle;
mod locale;
#[cfg(feature = "pseudo")]
pub mod pseudo;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use fluent_bundle::{FluentArgs, FluentValue};
use vellum_messages::{Arg, ArgName, Msg};

use crate::bundle::Bundle;
use crate::locale::LocaleOps;

/// The locale whose files are compiled in and which every other locale falls back to.
pub const ENGLISH: &str = "en-US";

/// More formatted strings than one screen shows. A cache that reaches it is emptied, so a
/// client that formats changing text every frame (a timer, a count) never grows it without end.
const CACHE_LIMIT: usize = 4096;

/// A locale's messages and operations. Cloning shares them.
#[derive(Clone)]
pub struct Words {
    inner: Arc<Inner>,
}

struct Inner {
    /// The locale's operations.
    ops: Arc<LocaleOps>,
    /// The locale's bundle, if it is not English, then the English bundle.
    bundles: Vec<Bundle>,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    plain: HashMap<Msg, String>,
    extra: HashMap<(Msg, Vec<(ArgName, Arg)>), String>,
}

/// Why a locale's words could not be loaded.
#[derive(Debug)]
pub enum WordsError {
    /// The locale is not a BCP 47 language tag such as `ja` or `en-US`.
    Locale(String),
    /// A folder or file could not be read.
    Io { path: String, error: std::io::Error },
    /// A Fluent file has a syntax error or defines a message twice.
    Parse { file: String, errors: Vec<String> },
}

impl fmt::Display for WordsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WordsError::Locale(locale) => write!(f, "`{locale}` is not a locale"),
            WordsError::Io { path, error } => write!(f, "read {path}: {error}"),
            WordsError::Parse { file, errors } => write!(f, "{file}: {}", errors.join("; ")),
        }
    }
}

impl std::error::Error for WordsError {}

impl Words {
    /// The names of the English files compiled in, from `data/words/en-US`.
    pub fn english_files() -> impl Iterator<Item = &'static str> {
        bundle::ENGLISH.iter().map(|(name, _)| *name)
    }

    /// The English files compiled in, each with its text, for a tool that reads the messages'
    /// patterns rather than formatting them.
    pub fn english_sources() -> impl Iterator<Item = (&'static str, &'static str)> {
        bundle::ENGLISH.iter().copied()
    }

    /// English, from the files compiled into this library.
    pub fn english() -> Self {
        Self::new(ENGLISH).expect("the English files are valid Fluent")
    }

    /// The doubled-length test locale, where every word in the English files is followed by an
    /// accented copy of itself while variables, nested messages and symbols stay unchanged.
    #[cfg(feature = "pseudo")]
    pub fn doubled() -> Self {
        let files = pseudo::doubled(Self::english_sources());
        Self::build(ENGLISH, Some(files)).expect("the doubled English files are valid Fluent")
    }

    /// The Japanese test locale. Only message words change so the English selectors
    /// still exercise the same plural branches in replay tests.
    #[cfg(feature = "pseudo")]
    pub fn japanese() -> Self {
        let files = pseudo::japanese(Self::english_sources());
        Self::build(ENGLISH, Some(files)).expect("the Japanese test files are valid Fluent")
    }

    /// The words of `locale` with its operations. English messages are the only ones compiled
    /// in, so every other locale formats messages in English until its files are loaded with
    /// `load_folder`.
    pub fn new(locale: &str) -> Result<Self, WordsError> {
        Self::build(locale, None)
    }

    /// The words of `locale` from the `*.ftl` files in `folder`, with English for any message
    /// they lack.
    pub fn load_folder(locale: &str, folder: &Path) -> Result<Self, WordsError> {
        let files = bundle::read_folder(folder)?;
        Self::build(locale, Some(files))
    }

    fn build(locale: &str, files: Option<Vec<(String, String)>>) -> Result<Self, WordsError> {
        let (icu, fluent) = parse(locale)?;
        let ops = Arc::new(LocaleOps::new(&icu));
        let (english_icu, english_fluent) = parse(ENGLISH)?;
        let english_ops = if icu.id.language == english_icu.id.language {
            Arc::clone(&ops)
        } else {
            Arc::new(LocaleOps::new(&english_icu))
        };
        let mut bundles = Vec::new();
        if let Some(files) = files {
            bundles.push(bundle::bundle(fluent, &ops, files)?);
        }
        let english = bundle::ENGLISH
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()));
        bundles.push(bundle::bundle(english_fluent, &english_ops, english)?);
        Ok(Self {
            inner: Arc::new(Inner {
                ops,
                bundles,
                cache: Mutex::default(),
            }),
        })
    }

    /// The text of `message`. Nested messages are formatted first and passed in as text, and a
    /// literal is itself. The text is cached by message and arguments, so formatting the same
    /// message again (every frame) costs one lookup.
    pub fn format(&self, message: &Msg) -> String {
        if let Msg::Literal(text) = message {
            return text.clone();
        }
        if let Some(text) = self.cache().plain.get(message) {
            return text.clone();
        }
        let text = self.render(message, &[]);
        let mut cache = self.cache();
        if cache.plain.len() >= CACHE_LIMIT {
            cache.plain.clear();
        }
        cache.plain.insert(message.clone(), text.clone());
        text
    }

    /// The text of `message` with `extra` arguments added, such as the number of choices picked
    /// that the client adds to a prompt's button.
    pub fn format_with(&self, message: &Msg, extra: &[(ArgName, Arg)]) -> String {
        if extra.is_empty() {
            return self.format(message);
        }
        if let Msg::Literal(text) = message {
            return text.clone();
        }
        let key = (message.clone(), extra.to_vec());
        if let Some(text) = self.cache().extra.get(&key) {
            return text.clone();
        }
        let text = self.render(message, extra);
        let mut cache = self.cache();
        if cache.extra.len() >= CACHE_LIMIT {
            cache.extra.clear();
        }
        cache.extra.insert(key, text.clone());
        text
    }

    /// Empties the cache of formatted text, for a caller that knows the text it showed is gone.
    pub fn clear_cache(&self) {
        *self.cache() = Cache::default();
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        // The cache holds only finished strings, so one a panicking thread left is still sound.
        self.inner
            .cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn render(&self, message: &Msg, extra: &[(ArgName, Arg)]) -> String {
        let (id, args) = match message {
            Msg::Literal(text) => return text.clone(),
            Msg::Id(id, args) => (id, args),
        };
        let mut fluent = FluentArgs::new();
        for (name, arg) in args.iter().chain(extra) {
            let value = match arg {
                Arg::Number(number) => FluentValue::from(*number),
                Arg::Text(text) => FluentValue::from(text.clone()),
                Arg::Msg(nested) => FluentValue::from(self.format(nested)),
            };
            fluent.set(name.as_str(), value);
        }
        self.inner
            .bundles
            .iter()
            .find_map(|bundle| bundle::format(bundle, id.as_str(), &fluent))
            .unwrap_or_else(|| id.as_str().to_owned())
    }

    /// The order of two strings in the locale's sorting, such as Spanish `ñ` after `n`.
    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        self.inner.ops.compare(a, b)
    }

    /// `text` in lower case, by the locale's rules.
    pub fn lower(&self, text: &str) -> String {
        self.inner.ops.lower(text)
    }

    /// `text` in upper case, by the locale's rules.
    pub fn upper(&self, text: &str) -> String {
        self.inner.ops.upper(text)
    }

    /// A whole number with the locale's digits and grouping separators: `12,345` in English.
    pub fn number(&self, number: i64) -> String {
        self.inner.ops.number(number)
    }

    /// A whole number with its sign, unless it is zero: `+3`, `0`, `−3`. English writes the
    /// minus sign U+2212, as printed cards do.
    pub fn signed(&self, number: i64) -> String {
        self.inner.ops.signed(number)
    }

    /// Items joined as the locale writes a list: `a, b and c` in English.
    pub fn list(&self, items: &[String]) -> String {
        self.inner.ops.list(items)
    }

    /// Items joined as the locale writes a list of alternatives: `a, b or c` in English.
    pub fn list_or(&self, items: &[String]) -> String {
        self.inner.ops.list_or(items)
    }

    /// A name as an owner: in English the name, `apostrophe` (`'` or `’`, as the caller's text
    /// writes it) and `s`, as in `Opponent's`. Other languages put the owner in the message
    /// around the name, so they return the name unchanged.
    pub fn possessive(&self, name: &str, apostrophe: char) -> String {
        self.inner.ops.possessive(name, apostrophe)
    }
}

/// Two handles are equal when they share one locale's messages, so a view that holds a handle
/// is rebuilt when the player's language changes and not otherwise.
impl PartialEq for Words {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for Words {}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Words")
            .field("bundles", &self.inner.bundles.len())
            .finish_non_exhaustive()
    }
}

/// `locale` as the ICU4X formatters and the Fluent bundles each name it.
fn parse(
    locale: &str,
) -> Result<(icu_locale_core::Locale, unic_langid::LanguageIdentifier), WordsError> {
    let error = || WordsError::Locale(locale.to_owned());
    let icu = icu_locale_core::Locale::try_from_str(locale).map_err(|_| error())?;
    let fluent = locale.parse().map_err(|_| error())?;
    Ok((icu, fluent))
}
