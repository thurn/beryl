//! The failure notice: one short line at the top of the screen that tells the player something
//! went wrong, on every screen and in every layout. It stays until the player taps it or another
//! failure replaces it, and it is not a prompt: the rest of the screen takes input as before.
//! On a phone the screen's top edge is full of controls, so there the notice takes a band of its
//! own above the screen, as the frame rate readout does, and covers nothing. Only
//! `Input::Failure` raises it, so a refused command does not show one by itself.

use glam::Vec2;

use super::{Client, SessionCommand};
use app_screens::screens;
use kit_base::tokens::{color, size, space, type_style};
use kit_scene::SizeClass;
use kit_ui::element::{Align, floats, row, text};
use kit_ui::layout::FloatLook;
use kit_ui::widgets::button;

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
}

impl Failure {
    /// Every failure, in declaration order.
    pub const ALL: [Self; 4] = [
        Self::GameStopped,
        Self::SaveNotRestored,
        Self::SaveFailed,
        Self::SettingsReset,
    ];

    /// The line the notice shows.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::GameStopped => "The game stopped.",
            Self::SaveNotRestored => "A saved game could not be restored.",
            Self::SaveFailed => "Could not save. Check disk space.",
            Self::SettingsReset => "Settings were reset.",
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
        }
    }

    /// The failure with this story name, if any.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|failure| failure.name() == name)
    }

    /// Whether the notice carries the button that resumes the game from its save.
    fn resumes(self) -> bool {
        self == Self::GameStopped
    }
}

/// A press on the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Press {
    /// The panel outside its button: the notice goes away.
    Dismiss,
    /// The `Resume` button: the session resumes the game from its save, and the notice goes
    /// away.
    Resume,
}

impl Client {
    /// Shows the notice for `failure` in place of any notice already shown.
    pub(super) fn show_failure(&mut self, failure: Failure) {
        let mut notice = row()
            .name(NOTICE)
            .background(color::TIMING_REFUSAL)
            .border((color::STAT_DOWN, 1.0))
            .radius(size::TIMING_REFUSAL_RADIUS)
            .gap(size::TIMING_REFUSAL_PADDING_X)
            .align_items(Align::Center)
            .min_height(size::ICON_BUTTON)
            .on_press(Press::Dismiss)
            .child(text(failure.text()).style(type_style::TIMING_REFUSAL));
        if failure.resumes() {
            let mut resume = button(RESUME)
                .on_press(Press::Resume)
                .height(size::BUTTON_HEIGHT)
                .min_width(0.0);
            resume.style.padding = [0.0, size::BUTTON_PADDING, 0.0, size::BUTTON_PADDING];
            notice = notice.child(resume);
        }
        let (across, down) = (
            size::TIMING_REFUSAL_PADDING_X,
            size::TIMING_REFUSAL_PADDING_Y,
        );
        notice.style.padding = [down, across, down, across];
        self.layer.float(floats::FAILURE, Some(notice));
        self.make_room_for_failure();
    }

    /// The height of the band the notice takes above the screen: on a phone while it is shown,
    /// and otherwise none.
    pub(super) fn failure_band(&self) -> f32 {
        let compact = self.window.size_class == Some(SizeClass::Compact);
        (self.layer.float_size(floats::FAILURE))
            .filter(|_| compact)
            .map_or(0.0, |notice| notice.y + 2.0 * space::S)
    }

    /// Lays the screen out again when the notice's band changed, and puts the notice in place.
    fn make_room_for_failure(&mut self) {
        if self.window.size_class == Some(SizeClass::Compact) {
            self.resize(self.window);
        } else {
            self.place_failure();
        }
    }

    /// Puts the notice at the middle of the screen's top edge, inside the safe area: in its own
    /// band on a phone, and where the corner's gear stands from the top elsewhere.
    pub(super) fn place_failure(&mut self) {
        let band = self.failure_band();
        let top = self.layout_window().safe_area.top - band;
        let gap = if band > 0.0 {
            space::S
        } else {
            screens::GEAR_INSET
        };
        self.layer.set_float_look(
            floats::FAILURE,
            FloatLook {
                point: Vec2::new(self.window.size.width * 0.5, top + gap),
                anchor: Vec2::new(0.5, 0.0),
                ..FloatLook::default()
            },
        );
    }

    /// Carries out a press on the notice. Either press takes the notice away.
    pub(super) fn press_failure(&mut self, press: Press) {
        if press == Press::Resume {
            self.commands.push_back(SessionCommand::Resume);
        }
        self.layer.float(floats::FAILURE, None);
        self.make_room_for_failure();
        self.wake = kit_frame::frame::Wake::Now;
    }
}
