//! The locales that the inspector and interface tests can format messages in.

use std::sync::{Arc, LazyLock};

use vellum_words::Words;

/// A locale the inspector can run a scene or interface test in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Locale {
    #[default]
    English,
    Doubled,
    Japanese,
}

impl Locale {
    /// Parses a locale name given to `--locale`.
    ///
    /// # Errors
    ///
    /// When `name` is not a supported locale.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "en" | "en-US" | "english" => Ok(Self::English),
            "doubled" => Ok(Self::Doubled),
            "japanese" => Ok(Self::Japanese),
            other => Err(format!(
                "unknown locale {other:?}; expected en-US, doubled or japanese"
            )),
        }
    }

    /// The CLI name of this locale.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Doubled => "doubled",
            Self::Japanese => "japanese",
        }
    }

    /// The trailing path segment appended to a test's name for non-English variants, if any.
    #[must_use]
    pub const fn suffix(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Doubled | Self::Japanese => Some(self.name()),
        }
    }

    /// Splits the optional pseudo-locale suffix from a test name.
    pub(crate) fn from_test_name(name: &str) -> (&str, Self) {
        match name.rsplit_once('/') {
            Some((base, "doubled")) => (base, Self::Doubled),
            Some((base, "japanese")) => (base, Self::Japanese),
            _ => (name, Self::English),
        }
    }

    /// The small, checked-in font for the Japanese replay variant.
    pub(crate) fn font(self) -> Option<Arc<Vec<u8>>> {
        static JAPANESE: LazyLock<Arc<Vec<u8>>> = LazyLock::new(|| {
            Arc::new(include_bytes!("../../kit_text/tests/fonts/TestJapanese.otf").to_vec())
        });
        (self == Self::Japanese).then(|| Arc::clone(&JAPANESE))
    }

    /// A shared formatter for this locale.
    #[must_use]
    pub fn words(self) -> Words {
        match self {
            Self::English => game_table::words::english(),
            Self::Doubled => {
                static DOUBLED: LazyLock<Words> = LazyLock::new(Words::doubled);
                DOUBLED.clone()
            }
            Self::Japanese => {
                static JAPANESE: LazyLock<Words> = LazyLock::new(Words::japanese);
                JAPANESE.clone()
            }
        }
    }

    /// Translates an English button locator such as `button "View Battlefield"` to this locale
    /// so fixture end-presses and panel toggles still find their button in pseudo-locales.
    /// Locators for data (such as `card "..."`) are left unchanged.
    #[must_use]
    pub fn translate_locator(self, locator: &str) -> String {
        let Some(label) = locator
            .strip_prefix("button \"")
            .and_then(|rest| rest.strip_suffix('"'))
        else {
            return locator.to_owned();
        };
        let label = match self {
            Self::English => return locator.to_owned(),
            Self::Doubled => vellum_words::pseudo::double_text(label),
            Self::Japanese => vellum_words::pseudo::japanese_text(label),
        };
        format!("button \"{label}\"")
    }
}
