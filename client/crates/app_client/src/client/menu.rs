//! Navigation inside the start screen. A page keeps the identity of the
//! control that opened its child, even when a new layout gives it a new ID.

use app_screens::screens::Screen;
use app_screens::screens::start::menu::{BODY, MenuAction, Page};
use glam::Vec2;

use super::Client;

pub(super) struct Menu {
    pub page: Page,
    parents: Vec<Return>,
    arriving: Option<Position>,
}

struct Return {
    parent: Page,
    position: Position,
}

#[derive(Default)]
struct Position {
    opener: Option<Page>,
    offset: Vec2,
}

impl Client {
    /// The start page contributes to the identity of the displayed screen.
    /// A game, table or tool can cover the menu without taking its presentation.
    pub(super) fn menu_page(&self) -> Option<Page> {
        self.features
            .menu
            .as_ref()
            .filter(|_| self.features.screen == Screen::Start)
            .map(|menu| menu.page)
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
            self.features.menu = Some(Menu {
                page: Page::Home,
                parents: Vec::new(),
                arriving: Some(Position::default()),
            });
            return true;
        }
        let Some(parent) = self.menu_page() else {
            return false;
        };
        let Some(menu) = &mut self.features.menu else {
            return false;
        };
        match action {
            MenuAction::Visit(page) => {
                if !matches!(
                    (parent, page),
                    (
                        Page::Home,
                        Page::SinglePlayer | Page::Multiplayer | Page::About
                    ) | (Page::About, Page::DeveloperTools)
                ) {
                    return false;
                }
                let offset = self
                    .layer
                    .screen_element(BODY)
                    .and_then(|id| self.layer.scroll_offset(id))
                    .unwrap_or_default();
                menu.parents.push(Return {
                    parent,
                    position: Position {
                        opener: Some(page),
                        offset,
                    },
                });
                menu.page = page;
                menu.arriving = Some(Position::default());
            }
            MenuAction::Back => {
                let Some(previous) = menu.parents.pop() else {
                    return false;
                };
                menu.page = previous.parent;
                menu.arriving = Some(previous.position);
            }
            MenuAction::Preview => unreachable!(),
        }
        true
    }

    /// Layout now knows the new scroll bounds. Recover the position in points,
    /// then reveal the opener if reflow moved it out of view.
    pub(super) fn restore_menu_position(&mut self) {
        if self.menu_page().is_none() || self.features.sheet.is_some() {
            return;
        }
        let Some(position) = self
            .features
            .menu
            .as_mut()
            .and_then(|menu| menu.arriving.take())
        else {
            return;
        };
        if let Some(id) = self.layer.screen_element(BODY) {
            self.layer.set_scroll_offset(id, position.offset);
        }
        let focus = position.opener.or_else(|| match self.menu_page() {
            Some(Page::Home) => Some(Page::SinglePlayer),
            Some(Page::About) => Some(Page::DeveloperTools),
            _ => None,
        });
        let target =
            focus.and_then(|page| self.layer.screen_element(&self.words.format(&page.title())));
        self.layer.focus(target);
        if let Some(id) = target {
            self.layer.reveal(id);
        }
    }
}
