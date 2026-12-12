//! Navigation inside Start and the connected lobby. The retained layout supplies the full focus order,
//! including rows which scroll out of the frame. The page, its sheet and a
//! dropdown each have their own return position.

mod handoff;
mod input;

use app_screens::screens::start::menu::{BODY, MenuAction, Page};
use app_screens::screens::{Screen, tools::Tool};
use game_manual::features::lobby::{self, EntryMessage, Message as LobbyMessage};
use game_manual::screens::table_entries::EntryMode;
use glam::Vec2;
use kit_frame::frame::{ElementId, Role};
use kit_ui::element::Action;
use kit_ui::layout::{FocusStop, Layer};

use super::Client;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Location {
    Start(Page),
    Connecting,
    Lobby(lobby::Page),
}

pub(super) struct Menu {
    pub page: Page,
    /// An automatically focused search accepts typing immediately. Only an
    /// actual edit or a pointer press gives Cancel a text entry to dismiss.
    pub(super) editing_tool: Option<ElementId>,
    parents: Vec<(Page, Position)>,
    arriving: Option<Position>,
    reset_focus: bool,
    covered: Option<Position>,
    lobby_history: Vec<(lobby::Page, Position)>,
    report: Option<Position>,
    popup: Option<Position>,
    stops: Vec<FocusStop>,
    press: Option<input::Press>,
    pub motion: kit_fx::effects::menu::Motion,
    pub pointer: Option<Vec2>,
}

/// Retained IDs survive a resize. A remount can replace them and changing
/// language can rename a button, so keep the action too. The top of this
/// control anchors scrolling even when the preceding rows grow or shrink.
#[derive(Default)]
pub(super) struct Position {
    id: Option<ElementId>,
    action: Option<Action>,
    name: Option<String>,
    semantic: Option<String>,
    index: Option<usize>,
    top: Option<f32>,
}

impl Menu {
    fn back(&mut self) -> bool {
        let Some((page, position)) = self.parents.pop() else {
            return false;
        };
        self.page = page;
        self.arriving = Some(position);
        true
    }

    /// On success Leave returns to Multiplayer. A refusal instead uncovers
    /// the same fields and submit button that opened the lobby.
    pub(super) fn table_opened(&mut self) {
        if matches!(self.page, Page::TableForm(_)) {
            self.covered = None;
            self.back();
        }
    }

    fn position(&self, layer: &Layer) -> Position {
        let Some(id) = layer.focused() else {
            return Position::default();
        };
        let index = self.stops.iter().position(|stop| stop.id == id);
        let top = index.and_then(|at| {
            let (area, y) = self.stops[at].area?;
            Some(y - layer.scroll_offset(area)?.y)
        });
        Position {
            id: Some(id),
            semantic: None,
            action: layer.press_of(id).cloned(),
            name: layer
                .name_of(id)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            index,
            top,
        }
    }

    fn restore(&self, layer: &mut Layer, position: &Position) {
        let find = |id: ElementId| self.stops.iter().find(|stop| stop.id == id);
        let target = position
            .id
            .and_then(find)
            .or_else(|| {
                let key = position.semantic.as_deref()?;
                self.stops
                    .iter()
                    .find(|stop| handoff::control(layer, stop.id) == Some(key))
            })
            .or_else(|| {
                let action = position.action.as_ref()?;
                self.stops
                    .iter()
                    .find(|stop| layer.press_of(stop.id) == Some(action))
            })
            .or_else(|| find(layer.screen_element(position.name.as_deref()?)?))
            .or_else(|| {
                // Disabling Save must not focus the preceding text field
                // and reopen the keyboard. Prefer the closest other action.
                position.action.as_ref()?;
                let index = position.index?;
                self.stops
                    .iter()
                    .enumerate()
                    .filter(|(_, stop)| layer.press_of(stop.id).is_some())
                    .min_by_key(|(at, _)| at.abs_diff(index))
                    .map(|(_, stop)| stop)
            })
            .or_else(|| {
                self.stops
                    .get(position.index?.min(self.stops.len().saturating_sub(1)))
            })
            .or_else(|| self.stops.iter().find(|stop| stop.area.is_some()))
            // A detail page can have only Close and a footer. On a
            // confirmation the first footer action is the safe answer.
            .or_else(|| self.stops.iter().find(|stop| stop.group.is_some()))
            .or_else(|| self.stops.first());
        layer.focus(target.map(|stop| stop.id));
        if let Some(stop) = target {
            if let Some((area, y)) = stop.area {
                if let Some(top) = position.top.filter(|_| {
                    position
                        .semantic
                        .as_deref()
                        .is_none_or(|key| handoff::control(layer, stop.id) == Some(key))
                }) {
                    layer.set_scroll_offset(area, Vec2::new(0.0, y - top));
                } else if position.id.is_none() {
                    layer.set_scroll_offset(area, Vec2::ZERO);
                }
            }
            layer.reveal(stop.id);
        }
    }
}

impl Client {
    /// Use the same page and Back path for a direct open, a returning
    /// session and a visit through the menu. The host can send a game
    /// before any menu is mounted.
    pub(super) fn begin_menu(&mut self, page: Page) {
        if self.mouse().is_none() {
            self.show_focus();
        }
        let mut menu = Menu {
            editing_tool: None,
            page,
            parents: Vec::new(),
            arriving: Some(Position::default()),
            reset_focus: false,
            covered: None,
            lobby_history: Vec::new(),
            report: None,
            popup: None,
            stops: Vec::new(),
            press: None,
            motion: kit_fx::effects::menu::Motion::default(),
            pointer: None,
        };
        menu.path_to(page);
        self.features.menu = Some(menu);
    }

    pub(super) fn prepare_menu(&mut self) {
        if self.features.menu.is_some() {
            return;
        }
        let page = match self.features.screen {
            Screen::Start if self.game_in_progress() => Page::SinglePlayer,
            Screen::Start => Page::Home,
            Screen::Lobby => Page::Multiplayer,
            Screen::Gallery => Page::Tool(Tool::Stories),
            Screen::Testing => Page::Tool(Tool::Scenarios),
            Screen::Game if self.features.sheet == Some(app_screens::screens::Sheet::Analytics) => {
                Page::SinglePlayer
            }
            Screen::Game | Screen::Table => return,
        };
        self.begin_menu(page);
    }

    pub(super) fn open_destination(&mut self, screen: Screen) {
        let from = self.features.screen;
        // A replay and a playground example cover their tool. The ordinary
        // New Game action after a match has no tool to return to.
        if from == Screen::Game
            && screen == Screen::Start
            && let Some(tool) = self.features.tool()
        {
            self.features.screen = tool.screen();
            return;
        }
        self.features.screen = screen;
        match screen {
            Screen::Start if self.game_in_progress() => self.begin_menu(Page::SinglePlayer),
            Screen::Start => self.begin_menu(Page::Home),
            Screen::Gallery => self.begin_menu(Page::Tool(Tool::Stories)),
            Screen::Testing => self.begin_menu(Page::Tool(Tool::Scenarios)),
            _ => self.prepare_menu(),
        }
    }

    /// The start page contributes to the identity of the displayed screen.
    /// A game, table or tool can cover the menu without taking its presentation.
    pub(super) fn menu_page(&self) -> Option<Page> {
        self.features
            .menu
            .as_ref()
            .filter(|menu| {
                self.features.screen == menu.page.screen()
                    || self.features.sheet == Some(app_screens::screens::Sheet::Analytics)
            })
            .map(|menu| menu.page)
    }

    pub(super) fn menu_location(&self) -> Option<Location> {
        if self.features.screen == Screen::Lobby && self.features.menu.is_some() {
            return Some(
                if self.features.lobby_view.is_some()
                    || self.features.lobby().lobby.page == lobby::Page::ConfirmLeave
                {
                    Location::Lobby(self.features.lobby().lobby.shown())
                } else {
                    Location::Connecting
                },
            );
        }
        self.menu_page().map(Location::Start)
    }

    /// A dialog or a new page of results starts at its first control,
    /// even if focus was at the end of the previous list.
    pub(super) fn reset_menu_focus(&mut self) {
        if let Some(menu) = &mut self.features.menu {
            menu.reset_focus = true;
            menu.press = None;
        }
    }

    pub(super) fn navigate_menu(&mut self, action: MenuAction) -> bool {
        if self.features.sheet.is_some() {
            return false;
        }
        if action == MenuAction::Preview {
            if self.game_in_progress()
                || self.table_connected()
                || matches!(self.features.screen, Screen::Lobby | Screen::Table)
            {
                return false;
            }
            self.features.screen = Screen::Start;
            self.begin_menu(Page::Home);
            return true;
        }
        let Some(parent) = self.menu_page() else {
            return false;
        };
        // Closing a replacement setup returns to the match without conceding.
        if parent == Page::SinglePlayer && action == MenuAction::Back && self.game_in_progress() {
            self.features.screen = Screen::Game;
            return true;
        }
        if action == MenuAction::Quit {
            if parent == Page::Home && !self.quit_pending() {
                self.requests.push_back(crate::command::Request::Quit);
            }
            return false;
        }
        let Some(menu) = &mut self.features.menu else {
            return false;
        };
        match action {
            MenuAction::Visit(page) => {
                let tool = matches!(page, Page::Tool(tool) if tool.opens_from(parent));
                if !tool
                    && !matches!(
                        (parent, page),
                        (
                            Page::Home,
                            Page::SinglePlayer | Page::Multiplayer | Page::About
                        ) | (Page::Multiplayer, Page::TableForm(_))
                            | (Page::About, Page::DeveloperTools)
                    )
                {
                    return false;
                }
                menu.parents.push((parent, menu.position(&self.layer)));
                menu.page = page;
                menu.arriving = Some(Position::default());
            }
            MenuAction::Back => {
                if !menu.back() {
                    return false;
                }
            }
            MenuAction::Preview | MenuAction::Quit => unreachable!(),
        }
        menu.editing_tool = None;
        self.features.screen = menu.page.screen();
        let entry = match (parent, menu.page) {
            (_, Page::TableForm(EntryMode::Host)) => EntryMessage::Host,
            (_, Page::TableForm(EntryMode::Join)) => EntryMessage::Join,
            (Page::TableForm(_) | Page::Multiplayer, _) => EntryMessage::CancelEntry,
            _ => return true,
        };
        self.update_lobby(&LobbyMessage::Entry(entry));
        true
    }

    /// Remember the previous layout before a sheet or another screen replaces it.
    pub(super) fn leaving_menu(&mut self) -> Option<Position> {
        let (_, sheet, previous) = self.features.shown;
        let next = self.menu_location();
        let menu = self.features.menu.as_mut()?;
        if self.features.sheet == Some(app_screens::screens::Sheet::Analytics)
            && self.features.sheet != sheet
        {
            menu.press = None;
            return None;
        }
        let old = menu.position(&self.layer);
        if previous != next || sheet != self.features.sheet {
            menu.press = None;
        }
        if matches!(previous, Some(Location::Start(_))) {
            if sheet.is_none()
                && (self.features.sheet.is_some() || !matches!(next, Some(Location::Start(_))))
            {
                menu.covered = Some(old);
                return None;
            }
            return Some(old);
        }
        if self.features.screen != Screen::Lobby {
            menu.lobby_history.clear();
            menu.report = None;
            return None;
        }
        if sheet.is_none() && self.features.sheet.is_some() {
            menu.report = Some(old);
            return None;
        }
        if sheet.is_some() && self.features.sheet.is_none() {
            return menu.report.take();
        }
        if previous == next {
            return Some(old);
        }
        if let (Some(Location::Lobby(from)), Some(Location::Lobby(to))) = (previous, next) {
            if let Some(index) = menu.lobby_history.iter().rposition(|(page, _)| *page == to) {
                let (_, position) = menu.lobby_history.remove(index);
                menu.lobby_history.truncate(index);
                return Some(position);
            }
            if to != lobby::Page::Overview {
                menu.lobby_history.push((from, old));
            }
        }
        None
    }

    /// Called after layout, before drawing. A popup takes precedence over its
    /// page and owns input until it closes.
    pub(super) fn restore_menu_position(&mut self, previous: Option<Position>) {
        if self.menu_location().is_none() {
            return;
        }
        let Some(menu) = &mut self.features.menu else {
            return;
        };
        menu.stops = self.layer.focus_stops(true, |element| {
            element.name == BODY
                || element.name == kit_ui::widgets::amethyst::FOOTER
                || element.name == app_screens::failure::NOTICE
                || element.role == Role::Custom("section")
        });
        let popup = self.layer.menu_open();
        let entered = if std::mem::take(&mut menu.reset_focus) {
            Some(Position::default())
        } else if self.features.screen == menu.page.screen() {
            menu.arriving.take().or_else(|| {
                if self.features.sheet.is_none() {
                    menu.covered.take()
                } else {
                    None
                }
            })
        } else {
            None
        };
        if popup && menu.popup.is_none() {
            menu.popup = previous;
            menu.press = None;
            self.reveal_layer_focus();
        } else if let Some(position) =
            entered.or_else(|| (!popup).then(|| menu.popup.take()).flatten())
        {
            menu.press = None;
            menu.restore(&mut self.layer, &position);
        } else if let Some(position) = previous {
            if position.id.is_some() && position.index.is_some() {
                menu.restore(&mut self.layer, &position);
            }
        } else {
            menu.restore(&mut self.layer, &Position::default());
        }
        if self.focus_shown() && self.features.sheet.is_none() {
            self.layer.focus_tip();
        }
    }
}
