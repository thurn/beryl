//! The start screen's keyboard shortcuts, as its registry entry declares them: Enter does what
//! the primary button does (back to the game in progress, else a new one), G opens the gallery,
//! T opens the testing screen in a tools build of the app, which lists the recordings, and on
//! the desktop the keys of `lobby.host` (Cmd+N) open the host form, as the web's start screen
//! binds them. Escape goes back to the start screen from the gallery.

use game_manual::screens::table_entries::{EntryMode, HOST, host_press};
use kit_scene::{Keys, Shortcut};
use kit_ui::element::Action;
use vellum_messages::MessageId;
use vellum_protocol::SessionId;

use super::Message;
use super::menu::{MenuAction, Page};
use crate::screens::Screen;

/// The shortcuts, in the order `press` reads their indexes.
pub const SHORTCUTS: [Shortcut; 5] = [
    Shortcut::action_said("start_play", MessageId::ScreenPlay),
    Shortcut::action_said("start_gallery", MessageId::ScreenGallery),
    Shortcut::action_said("start_testing", MessageId::ScreenTesting),
    Shortcut::command_said(HOST, MessageId::ScreenHostATable),
    Shortcut::action_said("start_back", MessageId::ScreenBack),
];

/// What the start screen and the gallery show that their keys read.
#[derive(Clone, Copy, Debug)]
pub struct KeyInputs {
    pub screen: Screen,
    pub page: Option<Page>,
    /// Whether an engine game goes on (`in_progress`).
    pub in_progress: bool,
    pub session: Option<SessionId>,
    /// Whether the app lists recordings, as a tools build does.
    pub has_recordings: bool,
    /// Whether the start screen is laid out in a fitted column (`Inputs::column`), as on a
    /// phone, where it has no host key.
    pub in_column: bool,
}

/// What a press of the shortcut at `index` of `SHORTCUTS` sends, or `None` where it does
/// nothing on the screen shown.
#[must_use]
pub fn press(index: usize, input: KeyInputs) -> Option<Action> {
    if let Some(page) = input.page {
        return (page == Page::Multiplayer && index == 3 && can_host(input.in_column)).then(|| {
            Action::new(Message::Menu(MenuAction::Visit(Page::TableForm(
                EntryMode::Host,
            ))))
        });
    }
    let start = input.screen == Screen::Start;
    Some(match index {
        0 if start && input.in_progress => Action::new(Message::Open(Screen::Game)),
        0 if start => Action::new(Message::Start(input.session.filter(|_| input.in_progress))),
        1 | 2 if start => {
            let Keys::Action(id) = SHORTCUTS[index].keys else {
                return None;
            };
            return tool_press(id, input.has_recordings);
        }
        3 if start && !input.in_column => Action::new(host_press()),
        4 if input.screen == Screen::Gallery => Action::new(Message::Open(Screen::Start)),
        _ => return None,
    })
}

/// A tablet can have room for a desktop column even though it cannot host.
pub(super) const fn can_host(compact: bool) -> bool {
    !compact && !cfg!(any(target_os = "android", target_os = "ios"))
}

/// Only these two start shortcuts belong in the Developer Tools directory.
/// The menu handles confirmation and Back through its navigation bindings.
#[must_use]
pub fn tool_press(id: &str, has_recordings: bool) -> Option<Action> {
    let screen = match id {
        "start_gallery" => Screen::Gallery,
        "start_testing" if has_recordings => Screen::Testing,
        _ => return None,
    };
    Some(Action::new(Message::Open(screen)))
}
