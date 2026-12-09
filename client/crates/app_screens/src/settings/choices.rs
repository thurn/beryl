//! The settings that take one of a few values, each with the name the settings file and the
//! settings stories write it by.

/// A setting's value written as a word: its name in `settings.json` and in a settings story.
pub trait Named: Sized {
    /// The value's name.
    fn name(self) -> String;

    /// The value `name` names, or `None` when it names none.
    fn from_name(name: &str) -> Option<Self>;
}

/// Defines a setting with one of a fixed list of values, each named by a fixed word.
macro_rules! choice {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $( $(#[$variant_meta:meta])* $variant:ident = $word:literal, )+
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$variant_meta])* $variant, )+
        }

        impl $name {
            /// Every value, in the order the settings sheet lists them.
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            /// The value's name in the settings file and in a settings story.
            #[must_use]
            pub const fn word(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }
        }

        impl Named for $name {
            fn name(self) -> String {
                self.word().to_owned()
            }

            fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.word() == name)
            }
        }
    };
}

choice! {
    /// How the visual tier is chosen (docs/vellum-3d.md, "Choosing a tier").
    pub enum Graphics {
        /// Enhanced when a measurement at startup passes, then Baseline for the rest of the
        /// session if frames run late.
        #[default]
        Automatic = "automatic",
        /// Always Baseline.
        Baseline = "baseline",
        /// Enhanced wherever the renderer has it, and never stepped down.
        Enhanced = "enhanced",
    }
}

choice! {
    /// The language of the app's text. The settings sheet shows each in its own language.
    /// When there is no settings file, the host's system language picks the first value, if it
    /// is one of these.
    pub enum Locale {
        #[default]
        English = "english",
        Japanese = "japanese",
        French = "french",
        Italian = "italian",
        German = "german",
        Spanish = "spanish",
    }
}

impl Locale {
    /// The supported language whose BCP 47 primary language subtag matches `tag` (such as
    /// `"fr-CA"` or `"ja"`), or `None` when `tag` names another language.
    #[must_use]
    pub fn from_language_tag(tag: &str) -> Option<Self> {
        let primary = tag.trim().split(['-', '_']).next()?;
        if primary.eq_ignore_ascii_case("en") {
            Some(Self::English)
        } else if primary.eq_ignore_ascii_case("ja") {
            Some(Self::Japanese)
        } else if primary.eq_ignore_ascii_case("fr") {
            Some(Self::French)
        } else if primary.eq_ignore_ascii_case("it") {
            Some(Self::Italian)
        } else if primary.eq_ignore_ascii_case("de") {
            Some(Self::German)
        } else if primary.eq_ignore_ascii_case("es") {
            Some(Self::Spanish)
        } else {
            None
        }
    }
}

choice! {
    /// The most frames drawn each second.
    pub enum FpsLimit {
        /// As many as the display shows.
        #[default]
        Display = "display",
        Sixty = "60",
        Thirty = "30",
    }
}

choice! {
    /// Whether the app fills the screen or is a window.
    pub enum WindowMode {
        #[default]
        Fullscreen = "fullscreen",
        Windowed = "windowed",
    }
}

choice! {
    /// The share of the display's pixels drawn in full screen.
    pub enum RenderScale {
        #[default]
        Full = "100",
        Percent85 = "85",
        Percent70 = "70",
        Half = "50",
    }
}

impl RenderScale {
    /// The share of the display's width and height drawn, in percent.
    #[must_use]
    pub const fn percent(self) -> u32 {
        match self {
            Self::Full => 100,
            Self::Percent85 => 85,
            Self::Percent70 => 70,
            Self::Half => 50,
        }
    }
}

choice! {
    /// How much larger than the default text is drawn.
    pub enum FontScale {
        #[default]
        Normal = "100",
        Percent115 = "115",
        Percent130 = "130",
        Percent150 = "150",
    }
}

impl FontScale {
    /// Multiplier for logical font sizes.
    #[must_use]
    pub const fn factor(self) -> f32 {
        self.percent() as f32 / 100.0
    }

    /// The text's size as a share of the default, in percent.
    #[must_use]
    pub const fn percent(self) -> u32 {
        match self {
            Self::Normal => 100,
            Self::Percent115 => 115,
            Self::Percent130 => 130,
            Self::Percent150 => 150,
        }
    }
}

choice! {
    /// Whether motion is cut down to what shows a change.
    pub enum ReduceMotion {
        /// As the operating system's own setting says, which the host passes in.
        #[default]
        System = "system",
        On = "on",
        Off = "off",
    }
}

/// The window's size when windowed, in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WindowSize {
    #[default]
    Hd720,
    Hd900,
    Hd1080,
    /// A size the player gave the window by resizing it.
    Custom(u32, u32),
}

impl WindowSize {
    /// The sizes the settings sheet lists.
    pub const PRESETS: [Self; 3] = [Self::Hd720, Self::Hd900, Self::Hd1080];

    /// The width and height.
    #[must_use]
    pub const fn size(self) -> (u32, u32) {
        match self {
            Self::Hd720 => (1280, 720),
            Self::Hd900 => (1600, 900),
            Self::Hd1080 => (1920, 1080),
            Self::Custom(width, height) => (width, height),
        }
    }

    /// The listed size `width` by `height`, or a custom one when no listed size is that size.
    #[must_use]
    pub fn of(width: u32, height: u32) -> Self {
        Self::PRESETS
            .into_iter()
            .find(|preset| preset.size() == (width, height))
            .unwrap_or(Self::Custom(width, height))
    }
}

impl Named for WindowSize {
    /// The size as `<width>x<height>`, such as `1280x720`.
    fn name(self) -> String {
        let (width, height) = self.size();
        format!("{width}x{height}")
    }

    fn from_name(name: &str) -> Option<Self> {
        let (width, height) = name.split_once('x')?;
        let width: u32 = width.parse().ok().filter(|&n| n > 0)?;
        let height: u32 = height.parse().ok().filter(|&n| n > 0)?;
        Some(Self::of(width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;

    #[test]
    fn language_tags_map_to_the_six_supported_locales() {
        for (tag, expected) in [
            ("en", Some(Locale::English)),
            ("en-US", Some(Locale::English)),
            ("EN_gb", Some(Locale::English)),
            ("ja", Some(Locale::Japanese)),
            ("ja-JP", Some(Locale::Japanese)),
            ("fr", Some(Locale::French)),
            ("fr-CA", Some(Locale::French)),
            ("fr_CH", Some(Locale::French)),
            ("fr-Latn-CA", Some(Locale::French)),
            ("it-IT", Some(Locale::Italian)),
            ("de-DE", Some(Locale::German)),
            ("es-419", Some(Locale::Spanish)),
            ("pt-BR", None),
            ("zh-Hans", None),
            ("ko-KR", None),
            ("", None),
            ("   ", None),
            ("french", None),
        ] {
            assert_eq!(Locale::from_language_tag(tag), expected, "tag {tag:?}");
        }
    }
}
