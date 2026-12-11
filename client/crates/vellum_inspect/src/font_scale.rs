//! Interface font scale variants for the inspector and interface tests.

use app_client::settings::{FontScale, Named};
use kit_base::data::profiles::SizeClass;
use kit_base::geometry::Window;

use crate::pages::Windows;

/// Parses a font scale percentage given to `--font-scale`.
///
/// # Errors
///
/// When `value` is not a supported percentage.
pub fn parse(value: &str) -> Result<FontScale, String> {
    FontScale::from_name(value)
        .ok_or_else(|| format!("unknown font scale {value:?}; expected 100, 115, 130 or 150"))
}

/// Converts a numeric percentage from a profile or story header to a [`FontScale`].
#[must_use]
pub const fn from_percent(percent: u32) -> Option<FontScale> {
    match percent {
        100 => Some(FontScale::Normal),
        115 => Some(FontScale::Percent115),
        130 => Some(FontScale::Percent130),
        150 => Some(FontScale::Percent150),
        _ => None,
    }
}

/// The test-name suffix for `font_scale`, or `None` for the default 100% scale.
#[must_use]
pub fn suffix(font_scale: FontScale) -> Option<String> {
    match font_scale {
        FontScale::Normal => None,
        other => Some(format!("@{}", other.percent())),
    }
}

/// Splits an optional `/@<percent>` font-scale suffix from a test name.
#[must_use]
pub fn from_test_name(name: &str) -> (&str, FontScale) {
    match name.rsplit_once('/') {
        Some((base, "@115")) => (base, FontScale::Percent115),
        Some((base, "@130")) => (base, FontScale::Percent130),
        Some((base, "@150")) => (base, FontScale::Percent150),
        _ => (name, FontScale::Normal),
    }
}

/// The profile windows declared for `font_scale`, filtered by `windows`.
#[must_use]
pub fn windows(windows: Windows, font_scale: FontScale) -> Vec<Window> {
    let percent = font_scale.percent();
    let profiles = &crate::data::checkout_ref()
        .expect("repository tuning")
        .profiles;
    let classes: &[SizeClass] = match &windows {
        Windows::Class(class) => std::slice::from_ref(class),
        Windows::All => &[SizeClass::Regular, SizeClass::Compact],
        Windows::Profile(profile) => {
            return profile
                .definition()
                .font_scale_windows()
                .filter(|entry| entry.percent == percent)
                .map(|entry| entry.window)
                .collect();
        }
    };
    classes
        .iter()
        .flat_map(|&class| {
            profiles
                .iter()
                .filter(move |profile| profile.size_class == class)
        })
        .flat_map(|profile| {
            profile
                .font_scale_windows()
                .filter(move |entry| entry.percent == percent)
                .map(|entry| entry.window)
        })
        .collect()
}

/// The font-scale windows a story plays in, matching its authored profile when it has one.
pub(crate) fn story_windows(
    story: Option<&crate::stories::Story>,
    class: SizeClass,
    font_scale: FontScale,
) -> Vec<Window> {
    if matches!(story, Some(crate::stories::Story::Toolkit(_))) {
        return Vec::new();
    }
    let percent = font_scale.percent();
    if let Some(name) = story.and_then(|story| story.profile())
        && let Ok(profile) = crate::pages::inspection_profile(name)
    {
        return profile
            .definition()
            .font_scale_windows()
            .filter(|entry| entry.percent == percent)
            .map(|entry| entry.window)
            .collect();
    }
    if let Some(story) = story
        && let Ok(data) = crate::data::checkout_ref()
        && let authored = data.profiles.for_size(story.header().window)
        && authored.size_class == class
    {
        return authored
            .font_scale_windows()
            .filter(|entry| entry.percent == percent)
            .map(|entry| entry.window)
            .collect();
    }
    windows(Windows::Class(class), font_scale)
}

/// The pseudo-locale interface tests for `locale` matching `filter` and `windows`.
pub(crate) fn locale_tests(
    filter: &str,
    among: Option<&std::collections::BTreeSet<String>>,
    windows: Windows,
    locale: crate::locale::Locale,
) -> Result<Vec<crate::runner::Test>, String> {
    let recording_windows: Vec<_> = crate::pages::pseudo_windows()
        .into_iter()
        .filter(|window| match windows {
            Windows::Class(class) => window.size_class == Some(class),
            Windows::All | Windows::Profile(_) => true,
        })
        .collect();
    let names: Vec<_> = crate::recordings::entries()?
        .iter()
        .filter(|entry| among.is_none_or(|among| among.contains(entry.name)))
        .map(|entry| (entry.name.to_owned(), entry.seat()))
        .collect();
    let mut tests = Vec::new();
    for (recording, seat) in names {
        // A recording with more players than a profile seats is left out of its windows.
        let seated = match crate::recordings::seats(&recording, seat) {
            2 => recording_windows.clone(),
            seats => crate::pages::seated(&recording_windows, seats, None),
        };
        for window in &seated {
            let test = crate::runner::Test {
                recording: recording.clone(),
                seat: crate::cli::options::side_of(seat),
                size: window.size,
                scale: window.scale,
                profile: None,
                locale,
                font_scale: FontScale::Normal,
            };
            if test.name().starts_with(filter) {
                tests.push(test);
            }
        }
    }
    Ok(tests)
}
