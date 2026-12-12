//! How the client mounts the settings sheet: what its view reads, and what its concession and
//! its requests to open, close and change settings do.

use std::sync::Arc;

use app_screens::screens::Sheet;
use app_screens::screens::settings::{self, SettingsSheet};
use kit_ui::element::Element;

use super::{Features, Mounted, ViewInputs};
use crate::client::{Client, SessionCommand};

impl Mounted for SettingsSheet {
    fn mounted_view<'a>(features: &'a mut Features, inputs: ViewInputs<'_>) -> Option<&'a Element> {
        let input_tab = features.input_tab.view_state();
        let presentation = if features.menu.is_some()
            && !matches!(
                inputs.screen,
                app_screens::screens::Screen::Game | app_screens::screens::Screen::Table
            ) {
            settings::Presentation::Menu
        } else {
            settings::Presentation::Sheet
        };
        Some(features.slot::<Self>().view(settings::Inputs {
            presentation,
            screen: inputs.screen,
            window: inputs.window,
            words: inputs.hud.words.clone(),
            settings: inputs.settings,
            game_over: inputs.game_over,
            can_delegate: inputs.can_delegate,
            layout: settings::Layout::new(inputs.profile),
            data: Arc::clone(inputs.data),
            input: inputs.input.clone(),
            input_tab,
            mac: inputs.mac,
        }))
    }

    fn command(client: &mut Client, command: Self::Command) {
        match command {
            settings::Command::Concede => {
                if let Some(session) = client.session {
                    client.commands.push_back(SessionCommand::Concede(session));
                }
            }
            settings::Command::Delegate => {
                // The decision the prompt answers, so that a stale press is refused by the
                // session instead of answering a newer decision.
                if let Some(decision) = client.open_decision().map(|decision| decision.id) {
                    client
                        .commands
                        .push_back(SessionCommand::Delegate(decision));
                }
            }
        }
    }

    fn request(client: &mut Client, request: Self::Request) -> bool {
        match request {
            settings::Request::Open => client.change_sheet(Some(Sheet::Settings)),
            settings::Request::Close => client.change_sheet(None),
            settings::Request::ReportBug => client.change_sheet(Some(Sheet::BugReport)),
            settings::Request::Change(setting) => {
                client.set(setting);
                true
            }
            settings::Request::Bind { action, device } => client.press_input_cell(action, device),
            settings::Request::ResetInput => client.reset_input_bindings(),
            settings::Request::ClearInput => client.clear_input_tab(),
        }
    }
}
