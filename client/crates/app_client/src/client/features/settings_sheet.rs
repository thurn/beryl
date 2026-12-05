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
        Some(features.slot::<Self>().view(settings::Inputs {
            screen: inputs.screen,
            window: inputs.window,
            words: inputs.hud.words.clone(),
            settings: inputs.settings,
            game_over: inputs.game_over,
            layout: settings::Layout::new(inputs.profile),
            data: Arc::clone(inputs.data),
            input: inputs.input.clone(),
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
        }
    }
}
