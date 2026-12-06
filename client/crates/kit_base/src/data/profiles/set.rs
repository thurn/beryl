//! The shipped profiles in selection order, and the conditions that choose one for a window.

use std::collections::BTreeSet;

use serde::Deserialize;

use super::{Card, ProfileData, SizeClass, read};
use crate::geometry::{Size, Window};

/// Which way round a window must be for a profile to apply.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Wider than it is tall.
    Landscape,
    /// At least as tall as it is wide.
    Portrait,
}

impl Orientation {
    fn of(size: Size) -> Self {
        if size.width > size.height {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }
}

/// Whether to apply the profiles' touch-screen conditions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touch {
    /// A desktop host, driven by a mouse.
    #[default]
    Never,
    /// A phone or tablet host.
    Always,
    /// The inspection tools: a portrait window is a touch screen when a `touch` profile's
    /// test matrix lists its size.
    TestWindows,
}

/// Profiles ordered from the narrowest condition to the fallback.
#[derive(Clone, Debug, PartialEq)]
pub struct Profiles {
    automatic: Vec<ProfileData>,
    preview: Option<Box<ProfileData>>,
    touch: Touch,
}

/// The profile files in selection order, relative to the host's data directory.
pub const FILES: [&str; 3] = [
    "profiles/landscape.json",
    "profiles/phone.json",
    "profiles/desktop.json",
];

impl Profiles {
    /// Loads the layout profiles in selection order.
    ///
    /// # Errors
    ///
    /// Returns the file and field at fault if the profiles are invalid.
    pub fn parse(files: &[(&str, &str)], card: Card) -> Result<Self, String> {
        let mut profiles = Vec::with_capacity(files.len());
        let mut previous = 0.0;
        let mut names = BTreeSet::new();
        for (index, &(file, text)) in files.iter().enumerate() {
            let mut profile: ProfileData = read(file, text)?;
            profile.table.camera.card = card;
            profile.validate().map_err(|why| format!("{file}: {why}"))?;
            let fallback = index + 1 == files.len();
            if profile.shorter_side_below.is_none() != fallback
                || profile
                    .shorter_side_below
                    .is_some_and(|limit| limit < previous)
                || (fallback && (profile.orientation.is_some() || profile.touch))
            {
                return Err(format!(
                    "{file}: profiles must have nondecreasing size limits followed by one \
                     unconditional fallback"
                ));
            }
            if !names.insert(profile.name.clone()) {
                return Err(format!("{file}: duplicate profile name {}", profile.name));
            }
            previous = profile.shorter_side_below.unwrap_or(previous);
            profiles.push(profile);
        }
        if profiles.is_empty() {
            return Err("no layout profiles supplied".to_owned());
        }
        let mut profiles = Self {
            automatic: profiles,
            preview: None,
            touch: Touch::TestWindows,
        };
        for class in [SizeClass::Compact, SizeClass::Regular] {
            if !profiles.iter().any(|profile| profile.size_class == class) {
                return Err(format!(
                    "layout profiles are missing the {class:?} size class"
                ));
            }
        }
        for (profile, (file, _)) in profiles.iter().zip(files) {
            if profile
                .test_windows()
                .any(|window| !std::ptr::eq(profile, profiles.for_size(window.size)))
            {
                return Err(format!(
                    "{file}: test_matrix contains a window that selects another profile"
                ));
            }
            if profile
                .font_scale_windows()
                .any(|entry| !std::ptr::eq(profile, profiles.for_size(entry.window.size)))
            {
                return Err(format!(
                    "{file}: font_scale_windows contains a window that selects another profile"
                ));
            }
        }
        profiles.touch = Touch::Never;
        Ok(profiles)
    }

    /// The same profiles on a host whose screen is or is not a touch screen.
    #[must_use]
    pub fn with_touch(mut self, touch: Touch) -> Self {
        self.touch = touch;
        self
    }

    /// Selects a profile explicitly for all windows in this data set.
    ///
    /// # Errors
    ///
    /// Returns the file and field at fault if the preview profile is invalid or
    /// specifies a condition for automatic selection.
    pub fn with_preview(mut self, file: &str, text: &str, card: Card) -> Result<Self, String> {
        let mut profile: ProfileData = read(file, text)?;
        profile.table.camera.card = card;
        profile.validate().map_err(|why| format!("{file}: {why}"))?;
        if profile.shorter_side_below.is_some() || profile.orientation.is_some() || profile.touch {
            return Err(format!(
                "{file}: an explicit profile cannot set a selection condition"
            ));
        }
        self.preview = Some(Box::new(profile));
        Ok(self)
    }

    /// Selects an existing automatic profile for an authored window.
    #[must_use]
    pub fn selecting(&self, name: &str) -> Option<Self> {
        let profile = self.iter().find(|profile| profile.name == name)?;
        let mut profiles = self.clone();
        profiles.preview = Some(Box::new(profile.clone()));
        Some(profiles)
    }

    /// The explicit preview, the first matching automatic profile, or the fallback.
    ///
    /// A profile with a size limit applies when the window's shorter side is under it.
    /// A profile marked `touch` also applies to portrait touch windows at any size.
    /// Both paths respect the profile's orientation condition.
    #[must_use]
    pub fn for_size(&self, size: Size) -> &ProfileData {
        let orientation = Orientation::of(size);
        let touch_portrait = orientation == Orientation::Portrait && self.is_touch(size);
        self.preview
            .as_deref()
            .or_else(|| {
                self.iter().find(|profile| {
                    let Some(limit) = profile.shorter_side_below else {
                        return true;
                    };
                    (size.width.min(size.height) < limit || (touch_portrait && profile.touch))
                        && profile.orientation.is_none_or(|way| way == orientation)
                })
            })
            .expect("validated profiles have a fallback")
    }

    fn is_touch(&self, size: Size) -> bool {
        match self.touch {
            Touch::Never => false,
            Touch::Always => true,
            Touch::TestWindows => self
                .iter()
                .filter(|profile| profile.touch)
                .flat_map(|profile| {
                    profile
                        .test_windows()
                        .chain(profile.font_scale_windows().map(|entry| entry.window))
                })
                .any(|window| window.size == size),
        }
    }

    /// The automatic profile for a size class, used when a caller chooses only a class: the
    /// first that applies either way round, else the first of the class.
    ///
    /// # Panics
    ///
    /// If the class has no automatic profile. Loading profiles requires one for each class.
    #[must_use]
    pub fn for_size_class(&self, class: SizeClass) -> &ProfileData {
        let of_class = || {
            self.iter()
                .filter(move |profile| profile.size_class == class)
        };
        of_class()
            .find(|profile| profile.orientation.is_none())
            .or_else(|| of_class().next())
            .expect("validated profiles cover every size class")
    }

    /// Selects a size class for the window passed to existing layout consumers.
    #[must_use]
    pub fn resolve_window(&self, mut window: Window) -> Window {
        window.size_class = Some(self.for_size(window.size).size_class);
        window
    }

    /// The final profile, which applies when no condition does.
    #[must_use]
    pub fn fallback(&self) -> &ProfileData {
        self.automatic
            .last()
            .expect("validated profiles have a fallback")
    }

    /// The profiles eligible for automatic selection.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &ProfileData> + DoubleEndedIterator {
        self.automatic.iter()
    }

    /// The profile explicitly selected by the host, when present.
    #[must_use]
    pub fn preview(&self) -> Option<&ProfileData> {
        self.preview.as_deref()
    }
}
