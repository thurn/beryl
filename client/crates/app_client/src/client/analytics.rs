//! When the Analytics prompt opens, and what its answer saves. It opens before the opening hand
//! of the first match the player starts from the start screen on this install, when the host
//! has somewhere to send telemetry and the prompt has not been answered. Yes turns both
//! collection switches on and No turns both off; either is saved with the prompt marked as
//! answered, so it never opens again.

use super::Client;
use crate::command::Request;
use app_screens::screens::Sheet;
use app_screens::screens::analytics::Message;

impl Client {
    /// Takes the host's word on whether telemetry has a destination (`Input::Telemetry`).
    pub(super) fn set_telemetry_destination(&mut self, destination: bool) {
        self.update_analytics(Message::Destination(destination));
    }

    /// After a view has been taken: when it is the first view of a session the player has just
    /// started from the start screen, opens the prompt if it is still to be asked. The client
    /// keeps the game view so it can show the opening hand and mulligan controls after the answer.
    pub(super) fn ask_analytics(&mut self, new_session: bool) {
        let state = self.features.analytics();
        if !new_session || !state.match_chosen {
            return;
        }
        let destination = state.destination;
        self.update_analytics(Message::MatchChosen(false));
        if destination && !self.settings.analytics_answered && self.features.sheet.is_none() {
            self.change_sheet(Some(Sheet::Analytics));
        }
    }

    /// The player answered the prompt: `yes` sets both collection switches, which the host's
    /// telemetry follows once the settings are saved, and the prompt closes.
    pub(super) fn answer_analytics(&mut self, yes: bool) -> bool {
        if self.features.sheet != Some(Sheet::Analytics) {
            return false;
        }
        self.settings.collect_crash_reports = yes;
        self.settings.collect_gameplay_logs = yes;
        self.settings.analytics_answered = true;
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        self.change_sheet(None)
    }
}
