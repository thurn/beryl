//! The AI effort the start screen offers: the level the player chose, kept in the settings,
//! and the level calibration measured for this machine, which is the default until the player
//! moves the effort slider. Calibration never overwrites the player's own level.

use app_screens::screens::start;

use super::{Client, Request};

impl Client {
    /// Takes calibration's result: the level a decision takes about four seconds at on this
    /// processor, and the processor's brand and core count, which a later launch compares with
    /// its own to tell whether to calibrate again. The result is saved, and the start screen
    /// shows it unless the player has chosen a level of their own.
    pub(super) fn take_calibration(&mut self, level: u8, brand: String, cores: u32) {
        self.settings.calibrated_effort = Some(level);
        self.settings.calibrated_brand = Some(brand);
        self.settings.calibrated_cores = Some(cores);
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        self.show_saved_effort();
        self.show_screen();
    }

    /// Saves `level` as the player's own effort, set with the start screen's slider.
    pub(super) fn save_own_effort(&mut self, level: u8) {
        if self.settings.effort == Some(level) {
            return;
        }
        self.settings.effort = Some(level);
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
    }

    /// Gives the start screen the effort levels the settings hold.
    pub(super) fn show_saved_effort(&mut self) {
        self.update_start(&start::Message::SavedEffort {
            own: self.settings.effort,
            calibrated: self.settings.calibrated_effort,
        });
    }
}
