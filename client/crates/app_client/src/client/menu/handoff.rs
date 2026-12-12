//! Only stable menu destinations cross a library swap. Controls are named
//! by what they do, so changes to wording or language preserve focus. Table
//! names, invite codes and the contents of other editors stay out of this data.

use super::{
    Action, Client, ElementId, EntryMessage, EntryMode, Layer, LobbyMessage, Menu, MenuAction,
    Page, Position, Screen,
};
use app_screens::screens::{
    bug_report, settings,
    start::{self, FormatPick, Message},
};
use serde_json::{Map, Value, json};

const PAGES: [(Page, &str); 5] = [
    (Page::Home, "home"),
    (Page::SinglePlayer, "single-player"),
    (Page::Multiplayer, "multiplayer"),
    (Page::About, "about"),
    (Page::DeveloperTools, "developer-tools"),
];

fn route(page: Page) -> Option<&'static str> {
    PAGES
        .into_iter()
        .find(|(p, _)| *p == page)
        .map(|(_, key)| key)
}

pub(super) fn control(layer: &Layer, id: ElementId) -> Option<&'static str> {
    if layer.name_of(id) == Some(start::SEED) {
        return Some(start::SEED);
    }
    let action = layer.press_of(id)?;
    if let Some(message) = action.downcast_ref::<Message>() {
        return Some(match message {
            Message::Menu(MenuAction::Visit(Page::TableForm(EntryMode::Host))) => "host",
            Message::Menu(MenuAction::Visit(Page::TableForm(EntryMode::Join))) => "join",
            Message::Menu(MenuAction::Visit(page)) => return route(*page),
            Message::Menu(MenuAction::Back) => "back",
            Message::Menu(MenuAction::Quit) => "quit",
            Message::Open(Screen::Gallery) => "gallery",
            Message::Open(Screen::Testing) => "testing",
            Message::Format(FormatPick::Constructed) => "constructed",
            Message::Format(FormatPick::Commander) => "commander",
            Message::Opponents(1) => "one-opponent",
            Message::Opponents(2) => "two-opponents",
            Message::Opponents(3) => "three-opponents",
            Message::Opponents(4) => "four-opponents",
            Message::Opponents(5) => "five-opponents",
            Message::Dropdown(start::Side::Own) => "deck",
            Message::Dropdown(start::Side::Opponent) => "opponent-deck",
            Message::Effort(_) => "effort",
            Message::Advanced => "advanced",
            Message::FairDeal => "fair",
            Message::Start(_) => "start",
            _ => return None,
        });
    }
    if let Some(LobbyMessage::Entry(entry)) = action.downcast_ref::<LobbyMessage>() {
        return match entry {
            EntryMessage::Solo => Some("solo-table"),
            EntryMessage::Ai => Some("ai-table"),
            _ => None,
        };
    }
    if matches!(
        action.downcast_ref::<settings::Message>(),
        Some(settings::Message::Open)
    ) {
        return Some("settings");
    }
    matches!(
        action.downcast_ref::<bug_report::Message>(),
        Some(bug_report::Message::Export)
    )
    .then_some("export")
}

impl Menu {
    pub(in crate::client) fn can_swap(&self, retrying: bool) -> bool {
        (retrying || route(self.page).is_some()) && self.press.is_none() && self.popup.is_none()
    }

    pub(super) fn path_to(&mut self, page: Page) {
        self.parents.clear();
        if matches!(page, Page::DeveloperTools | Page::Tool(_)) {
            self.parent(Page::Home, Page::About);
            self.parent(Page::About, Page::DeveloperTools);
            if let Page::Tool(tool) = page {
                self.parents.push((
                    Page::DeveloperTools,
                    Position {
                        action: Some(Action::new(Message::Open(tool.screen()))),
                        ..Position::default()
                    },
                ));
            }
        } else if page != Page::Home {
            self.parent(Page::Home, page);
        }
        self.page = page;
    }

    fn parent(&mut self, parent: Page, child: Page) {
        self.parents.push((
            parent,
            Position {
                action: Some(Action::new(Message::Menu(MenuAction::Visit(child)))),
                ..Position::default()
            },
        ));
    }
}

impl Client {
    pub(in crate::client) fn menu_handoff(&self) -> Option<Value> {
        let menu = self.features.menu.as_ref()?;
        let page = route(self.menu_page()?)?;
        let mut saved = json!({"route":page, "advanced":self.features.start_advanced()});
        let focus = menu.position(&self.layer);
        if let Some(key) = focus.id.and_then(|id| control(&self.layer, id)) {
            saved["control"] = json!(key);
            if let Some(top) = focus.top {
                saved["top"] = json!(top);
            }
        }
        Some(saved)
    }

    /// Rebuild the path directly. Replaying clicks could submit a form or
    /// start a session after an update changed the order of the controls.
    pub(in crate::client) fn restore_menu(
        &mut self,
        handoff: &Map<String, Value>,
        configured: bool,
    ) {
        if self.screen() != Screen::Start || self.menu_page().is_none() {
            return;
        }
        let saved = handoff.get("menu");
        let key = saved.and_then(|v| v.get("route")).and_then(Value::as_str);
        let page = PAGES
            .into_iter()
            .find(|(_, name)| Some(*name) == key)
            .map_or_else(
                || {
                    if saved.is_none() && configured {
                        Page::SinglePlayer
                    } else {
                        Page::Home
                    }
                },
                |(p, _)| p,
            );
        let advanced = saved
            .and_then(|v| v.get("advanced"))
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                !self.features.start_form().seed.is_empty()
                    || self.features.handoff_focus.as_deref() == Some(start::SEED)
            });
        if advanced && !self.features.start_advanced() {
            self.update_start(&Message::Advanced);
        }
        let Some(menu) = self.features.menu.as_mut() else {
            return;
        };
        menu.path_to(page);
        let semantic = saved
            .and_then(|v| v.get("control"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let top = saved
            .and_then(|v| v.get("top"))
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && value.abs() <= f64::from(f32::MAX))
            .map(|value| value as f32);
        let legacy = self.features.handoff_focus.take();
        menu.arriving = Some(Position {
            name: if semantic.is_none() { legacy } else { None },
            semantic,
            top,
            ..Position::default()
        });
    }
}
