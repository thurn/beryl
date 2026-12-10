//! The failure notice: one short line at the top of the screen that tells the player something
//! went wrong, on every screen and in every layout. It stays until the player taps it or another
//! failure replaces it, and it is not a prompt: the rest of the screen takes input as before.
//! This module builds the panel and says where it goes. The client shows it, because the client
//! owns the float layer and lays the screen out again when the notice takes a band on a phone.

use glam::Vec2;

use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Align, Element, row, text};
use kit_ui::layout::FloatLook;
use kit_ui::widgets::button;

use crate::screens::GEAR_INSET;

/// The name of the notice's panel in the frame, which tests and the interface checks find it by.
pub const NOTICE: &str = "failure notice";

/// The label of the button that restarts a stopped game from its save.
pub const RESUME: &str = "Resume";

/// A failure the player is told about with the failure notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The game or the session thread stopped.
    GameStopped,
    /// A saved game could not be restored, so the player starts without it.
    SaveNotRestored,
    /// Saving the game failed. Play goes on.
    SaveFailed,
    /// The saved settings could not be read, so the defaults apply.
    SettingsReset,
    /// The session refused to start the game the player asked for, so the start screen is
    /// back with its form as it was.
    GameNotStarted,
}

impl Failure {
    /// Every failure, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::GameStopped,
        Self::SaveNotRestored,
        Self::SaveFailed,
        Self::SettingsReset,
        Self::GameNotStarted,
    ];

    /// The line the notice shows.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::GameStopped => "The game stopped.",
            Self::SaveNotRestored => "A saved game could not be restored.",
            Self::SaveFailed => "Could not save. Check disk space.",
            Self::SettingsReset => "Settings were reset.",
            Self::GameNotStarted => "The game could not start.",
        }
    }

    /// The name a story's failure event gives it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::GameStopped => "game-stopped",
            Self::SaveNotRestored => "save-not-restored",
            Self::SaveFailed => "save-failed",
            Self::SettingsReset => "settings-reset",
            Self::GameNotStarted => "game-not-started",
        }
    }

    /// The failure with this story name, if any.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| failure.name() == name)
    }
}

/// A press on the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// The panel outside its button: the notice goes away.
    Dismiss,
    /// The `Resume` button: the session resumes the game from its save, and the notice goes
    /// away.
    Resume,
}

/// The notice's panel for `failure`, at most `max_width` points wide so it stays inside the
/// window's safe area. Only `GameStopped` carries the `Resume` button.
#[must_use]
pub fn notice(failure: Failure, max_width: f32) -> Element {
    let mut notice = row()
        .name(NOTICE)
        .background(color::TIMING_REFUSAL)
        .border((color::STAT_DOWN, 1.0))
        .radius(size::TIMING_REFUSAL_RADIUS)
        .gap(size::TIMING_REFUSAL_PADDING_X)
        .align_items(Align::Center)
        .min_height(size::ICON_BUTTON)
        .max_width(max_width)
        .on_press(Press::Dismiss)
        .child(text(failure.text()).style(type_style::TIMING_REFUSAL));
    if failure == Failure::GameStopped {
        // The button is as tall as a touch target, not a full action button, so the notice ends
        // above the opponent's phase stops in the narrowest desktop windows.
        let mut resume = button(RESUME)
            .on_press(Press::Resume)
            .height(size::ICON_BUTTON)
            .min_width(0.0)
            .shrink(0.0);
        resume.style.padding = [0.0, size::BUTTON_PADDING, 0.0, size::BUTTON_PADDING];
        notice = notice.child(resume);
    }
    let (across, down) = (
        size::TIMING_REFUSAL_PADDING_X,
        size::TIMING_REFUSAL_PADDING_Y,
    );
    notice.style.padding = [down, across, down, across];
    notice
}

/// The height of the band a notice of `height` takes above a phone's screen. On a phone the
/// screen's top edge is full of controls, so the notice takes a band of its own there, as the
/// frame rate readout does, and covers nothing.
#[must_use]
pub fn band(height: f32) -> f32 {
    height + 2.0 * space::S
}

/// Maximum width of a notice inside a safe area `safe_width` points wide, leaving a small
/// margin on each side.
#[must_use]
pub fn max_width(safe_width: f32) -> f32 {
    (safe_width - 2.0 * space::S).max(0.0)
}

/// Where the notice goes in a safe area spanning `safe_left..safe_left + safe_width` whose top
/// starts `safe_top` down, when it takes a band `band` high (zero off a phone): at the middle of
/// the top edge, in its band, or where the corner's gear stands from the top.
#[must_use]
pub fn look(safe_left: f32, safe_width: f32, safe_top: f32, band: f32) -> FloatLook {
    let gap = if band > 0.0 { space::S } else { GEAR_INSET };
    FloatLook {
        point: Vec2::new(safe_left + safe_width * 0.5, safe_top - band + gap),
        anchor: Vec2::new(0.5, 0.0),
        ..FloatLook::default()
    }
}
