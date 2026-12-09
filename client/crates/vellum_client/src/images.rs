//! Where a tools build's run gets card images (`--images` and `VELLUM_IMAGES`): Scryfall, a stub
//! server, or nowhere, so that a smoke or a headless play neither downloads images nor waits on
//! the network. A release build always uses Scryfall.

use vellum_host::ImageOrigin;

/// The environment variable a script sets in place of `--images`, with the same values.
pub const VARIABLE: &str = "VELLUM_IMAGES";

/// The value of [`VARIABLE`], if it is set.
pub fn from_environment() -> Option<String> {
    std::env::var(VARIABLE).ok()
}

/// The origin `--images` gives, or else the environment's, or else `default`.
///
/// # Errors
///
/// When the value it reads names no origin.
pub fn chosen(
    option: Option<String>,
    environment: Option<String>,
    default: ImageOrigin,
) -> Result<ImageOrigin, String> {
    match (option, environment) {
        (Some(text), _) => ImageOrigin::parse(&text).map_err(|why| format!("--images: {why}")),
        (None, Some(text)) => ImageOrigin::parse(&text).map_err(|why| format!("{VARIABLE}: {why}")),
        (None, None) => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_wins_over_the_environment_and_the_default() {
        let given = |text: &str| Some(text.to_owned());
        assert_eq!(chosen(None, None, ImageOrigin::Live), Ok(ImageOrigin::Live));
        assert_eq!(
            chosen(None, None, ImageOrigin::Nowhere),
            Ok(ImageOrigin::Nowhere)
        );
        assert_eq!(
            chosen(None, given("nowhere"), ImageOrigin::Live),
            Ok(ImageOrigin::Nowhere)
        );
        assert_eq!(
            chosen(None, given("live"), ImageOrigin::Nowhere),
            Ok(ImageOrigin::Live)
        );
        assert_eq!(
            chosen(given("live"), given("nowhere"), ImageOrigin::Nowhere),
            Ok(ImageOrigin::Live)
        );
        assert!(
            chosen(None, given("elsewhere"), ImageOrigin::Nowhere)
                .unwrap_err()
                .starts_with(VARIABLE)
        );
    }
}
