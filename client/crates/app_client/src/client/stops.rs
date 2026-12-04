//! Settings and stops: what a change of either asks of the host and the session.

use beryl_protocol::protocol::Step;
use beryl_protocol::{GameUpdate, StopsSetting};
use game_hud::hud::steps;

use super::Client;
use crate::command::{Request, SessionCommand};
use crate::settings::{Setting, WindowMode, WindowSize};

impl Client {
    /// Changes a setting, asks the host to save the settings, and tells it the sound levels
    /// or the session the stops when those changed.
    pub(super) fn set(&mut self, setting: Setting) {
        self.settings.apply(setting);
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        match setting {
            Setting::Master(_) | Setting::Music(_) | Setting::Effects(_) | Setting::Muted(_) => {
                self.requests.push_back(Request::Audio {
                    master: self.settings.master,
                    music: self.settings.music,
                    effects: self.settings.effects,
                    muted: self.settings.muted,
                });
            }
            // The session makes the three automatic choices, so it is sent them with the
            // stops.
            Setting::FullControl(_)
            | Setting::AutoTap(_)
            | Setting::AutoOrder(_)
            | Setting::AutoReplacement(_) => self.send_stops(),
            Setting::FpsMonitor(_) => self.apply_frame_monitor_setting(),
            Setting::Colourblind(_) => self.apply_colourblind_setting(),
            Setting::ReduceMotion(_) => self.apply_motion(),
            // Each of these is read from the saved settings that `Request::SaveSettings`
            // carries. The host's frame loop changes the tier now. Not read yet: the host's
            // audio output will apply mute in the background; its window
            // and frame loop the frame limit, window mode, render scale and window size; and
            // it will send crash reports and game logs only while those are on. The client
            // will choose its text's language by the locale and scale its text by the font
            // scale.
            Setting::Graphics(_)
            | Setting::MuteInBackground(_)
            | Setting::FpsLimit(_)
            | Setting::WindowMode(_)
            | Setting::RenderScale(_)
            | Setting::WindowSize(_)
            | Setting::CollectCrashReports(_)
            | Setting::CollectGameplayLogs(_)
            | Setting::Locale(_)
            | Setting::FontScale(_) => {}
        }
    }

    /// The host's window changed between full screen and a window by a key: the setting
    /// follows it, and is saved as for any other change. A window already in that mode asks
    /// nothing.
    pub(super) fn window_mode_followed(&mut self, fullscreen: bool) {
        let mode = if fullscreen {
            WindowMode::Fullscreen
        } else {
            WindowMode::Windowed
        };
        if self.settings.window_mode != mode {
            self.set(Setting::WindowMode(mode));
        }
    }

    /// The player resized the host's window by hand to `width` by `height` points: that size
    /// becomes the current size choice, saved as for any other change.
    pub(super) fn window_size_followed(&mut self, width: u32, height: u32) {
        let size = WindowSize::of(width, height);
        if self.settings.window_size != size {
            self.set(Setting::WindowSize(size));
        }
    }

    /// Applies a stop toggle to the saved settings and forwards it when the
    /// session accepts settings changes.
    pub(super) fn toggle_stop(&mut self, step: Step, theirs: bool) {
        let set = if theirs {
            &mut self.settings.stops.theirs
        } else {
            &mut self.settings.stops.yours
        };
        *set = steps::toggled(*set, step);
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        self.send_stops();
    }

    pub(super) fn receive_stops(&mut self, update: &GameUpdate) {
        let at = self
            .features
            .prompts
            .decision()
            .map(|decision| (update.session, decision));
        let held = update.view.stops;
        self.features
            .update_steps(steps::SyncStops::Receive { at, held });
        self.send_stops_from(held);
    }

    pub(super) fn send_stops(&mut self) {
        if let Some(update) = self.show.latest() {
            self.send_stops_from(update.view.stops);
        }
    }

    /// The session takes stops only at the player's decision. A setting made
    /// while the opponent acts is sent at the next decision.
    fn send_stops_from(&mut self, held: StopsSetting) {
        let (Some(session), Some(_)) = (self.session, self.features.prompts.decision()) else {
            return;
        };
        let want = self.settings.stops;
        if self
            .features
            .update_steps(steps::SyncStops::Send { held, want })
        {
            self.commands
                .push_back(SessionCommand::SetStops(session, want));
        }
    }
}
