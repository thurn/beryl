//! The locales that the inspector and interface tests can format messages in.

use std::sync::LazyLock;

use beryl_words::Words;

/// A locale the inspector can run a scene or interface test in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Locale {
    #[default]
    English,
    Doubled,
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
            other => Err(format!(
                "unknown locale {other:?}; expected en-US or doubled"
            )),
        }
    }

    /// The CLI name of this locale.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Doubled => "doubled",
        }
    }

    /// The trailing path segment appended to a test's name for non-English variants, if any.
    #[must_use]
    pub const fn suffix(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Doubled => Some("doubled"),
        }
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
        }
    }

    /// Translates an English button locator such as `button "View Battlefield"` to this locale
    /// so fixture end-presses and panel toggles still find their button in pseudo-locales.
    /// Locators for data (such as `card "..."`) are left unchanged.
    #[must_use]
    pub fn translate_locator(self, locator: &str) -> String {
        if self == Self::Doubled
            && let Some(rest) = locator.strip_prefix("button \"")
            && let Some(label) = rest.strip_suffix('"')
        {
            return format!("button \"{}\"", beryl_words::pseudo::double_text(label));
        }
        locator.to_owned()
    }
}
