//! Where the asset workers download card images from. A shipped build always uses Scryfall; the
//! tools build lets a run name a stub server or no host at all, so that a smoke or a headless
//! play neither downloads images nor waits on a network.

use vellum_art::Origins;

/// Where card images download from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageOrigin {
    /// Scryfall's hosts ([`vellum_art::SCRYFALL`]), the only origin a shipped build uses.
    #[default]
    Live,
    /// One server's base address, such as `http://127.0.0.1:8123`, for both card images and
    /// card backs.
    At(&'static str),
    /// No host: every image the cache lacks fails at once, without opening a connection, and
    /// the card is drawn without its scan.
    Nowhere,
}

impl ImageOrigin {
    /// Reads `live`, `nowhere`, or an `http://` or `https://` base address.
    ///
    /// # Errors
    ///
    /// When `text` is none of these.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "live" => Ok(Self::Live),
            "nowhere" => Ok(Self::Nowhere),
            url if url.starts_with("http://") || url.starts_with("https://") => {
                // `Origins` borrows its addresses for as long as the art cache lives, which is
                // the rest of the run. The option is read once at startup, so leaking its one
                // string costs a few bytes once and keeps `Origins` free of an owner.
                Ok(Self::At(Box::leak(
                    url.trim_end_matches('/').to_owned().into_boxed_str(),
                )))
            }
            _ => Err(format!(
                "images come from live, nowhere or an http:// or https:// address, not '{text}'"
            )),
        }
    }

    /// The word or base address that `parse` reads back as this origin.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::At(base) => base,
            Self::Nowhere => "nowhere",
        }
    }

    /// The hosts the art cache downloads from.
    #[must_use]
    pub fn origins(self) -> Origins<'static> {
        match self {
            Self::Live => vellum_art::SCRYFALL,
            Self::At(base) => Origins {
                cards: base,
                backs: base,
            },
            Self::Nowhere => Origins::NOWHERE,
        }
    }
}

impl From<ImageOrigin> for Origins<'static> {
    fn from(origin: ImageOrigin) -> Self {
        origin.origins()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_word_names_its_origin() {
        assert_eq!(ImageOrigin::parse("live"), Ok(ImageOrigin::Live));
        assert_eq!(ImageOrigin::parse("nowhere"), Ok(ImageOrigin::Nowhere));
        assert_eq!(
            ImageOrigin::parse("http://127.0.0.1:8123/").map(ImageOrigin::origins),
            Ok(Origins {
                cards: "http://127.0.0.1:8123",
                backs: "http://127.0.0.1:8123",
            })
        );
        assert!(ImageOrigin::parse("scryfall").is_err());
        assert_eq!(ImageOrigin::default().origins(), vellum_art::SCRYFALL);
    }
}
