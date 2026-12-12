//! Mounts the start screen and carries out the commands and requests of its new-game form.

use app_screens::failure::Failure;
use app_screens::screens::analytics::Message as AnalyticsMessage;
use app_screens::screens::start::{self, StartScreen};
use app_screens::screens::{
    Screen,
    start::menu::{MenuAction, Page},
    tools::Tool,
};
use kit_ui::element::Element;

use super::{Client, Features, Mounted, SessionCommand, ViewInputs};

impl Client {
    /// The session refused the game the start screen asked for. No view will follow, so the
    /// start screen stops waiting for one and comes back, if the player had already been taken
    /// to the game screen, and the failure notice says the game could not start.
    pub(crate) fn start_refused(&mut self) {
        self.update_analytics(AnalyticsMessage::MatchChosen(false));
        self.update_start(&start::Message::StartRefused);
        self.features.screen = Screen::Start;
        self.show_failure(Failure::GameNotStarted);
        self.show_screen();
    }
}

impl Features {
    /// Direct launches of Gallery and Testing keep their standalone layout.
    pub(in crate::client) fn tool(&self) -> Option<Tool> {
        match self.menu.as_ref()?.page {
            Page::Tool(tool) => Some(tool),
            _ => None,
        }
    }

    /// The start screen's new-game form as the player has set it.
    pub fn start_form(&self) -> start::Form {
        self.state_of::<StartScreen>().form()
    }

    pub fn resuming(&self) -> bool {
        self.state_of::<StartScreen>().resuming()
    }

    pub fn start_advanced(&self) -> bool {
        self.state_of::<StartScreen>().advanced()
    }

    /// Whether the start screen waits for a fair deal's game to start.
    pub fn start_dealing(&self) -> bool {
        self.state_of::<StartScreen>().dealing()
    }

    /// Whether a deck dropdown of the start screen has its list open.
    pub fn start_dropdown_open(&self) -> bool {
        self.state_of::<StartScreen>().open_dropdown().is_some()
    }
}

impl Mounted for StartScreen {
    fn mounted_view<'a>(features: &'a mut Features, inputs: ViewInputs<'_>) -> Option<&'a Element> {
        let (has_recordings, entries) = inputs.start?;
        let in_progress = start::in_progress(inputs.view);
        let page = features.menu.as_ref().map(|menu| menu.page);
        let build = start::menu::Build {
            version: features.update_notice.version,
            commit: features.settings_state().short_commit(),
        };
        Some(features.slot::<Self>().view(start::Inputs {
            page,
            build,
            tooltip: inputs.hud.data.flat.tooltip,
            window: inputs.window,
            column: inputs.profile.screen_column(),
            in_progress,
            session: inputs.session.filter(|_| in_progress),
            has_recordings,
            fields: inputs.fields,
            entries,
            words: inputs.hud.words,
        }))
    }

    fn command(client: &mut Client, command: Self::Command) {
        let command = match command {
            start::Command::Concede(session) => SessionCommand::Concede(session),
            start::Command::Start(request) => {
                client.update_analytics(AnalyticsMessage::MatchChosen(true));
                SessionCommand::Start(request)
            }
        };
        client.commands.push_back(command);
    }

    fn request(client: &mut Client, request: Self::Request) -> bool {
        match request {
            start::Request::ConfirmReplacement => {
                client.enter_dialog();
                true
            }
            start::Request::Menu(action) => client.navigate_menu(action),
            start::Request::Open(screen) => {
                if client.menu_page() == Some(Page::DeveloperTools) {
                    let tool = match screen {
                        Screen::Gallery => Some(Tool::Stories),
                        Screen::Testing => Some(Tool::Scenarios),
                        _ => None,
                    };
                    if let Some(tool) = tool {
                        return client.navigate_menu(MenuAction::Visit(Page::Tool(tool)));
                    }
                }
                // A game that covered a tool returns to the same route. The
                // menu retained the selected control and its scroll position.
                client.features.screen = match (screen, client.features.tool()) {
                    (Screen::Start, Some(tool)) => tool.screen(),
                    _ => screen,
                };
                client.change_sheet(None)
            }
            start::Request::AwaitGame => {
                client.features.screen = Screen::Start;
                true
            }
            start::Request::EnterGame => {
                client.features.screen = Screen::Game;
                client.change_sheet(None)
            }
            start::Request::ResumeGame => {
                if client.features.menu.take().is_some() {
                    client.change_sheet(None);
                }
                client.features.screen = Screen::Game;
                true
            }
            start::Request::SaveEffort(level) => {
                client.save_own_effort(level);
                false
            }
        }
    }
}
