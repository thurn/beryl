//! The keys the client takes: the open overlay's and the focused control's first, then the
//! catalog's and the shortcuts.

use app_screens::screens::{slider_level, slider_to};
use kit_scene::Reach;
use kit_scene::input::KeyResponse;
use kit_ui::element::Action;
use kit_ui::input::{Key, KeyCode, KeyPhase};
use kit_ui::layout::Navigation;
use kit_ui::widgets::STEP;

use super::Client;

impl Client {
    /// Gives the open overlay and focused control the key before looking for shortcuts.
    pub(in crate::client) fn key(&mut self, key: Key) {
        if self.menu_location().is_some() {
            self.menu_key(key);
            return;
        }
        // Full control's held key is seen first, so that its up ends the hold whatever is open.
        if self.hold_key(key) || key.phase == KeyPhase::Up {
            return;
        }
        let action = kit_scene::input::key(
            self,
            |client| client.focused_key(key),
            |client| client.shortcut(key),
        );
        if let Some(KeyResponse::Action(action)) = action {
            self.dispatch(&action);
        }
    }

    /// Navigation, scrolling and editing can consume a key without returning an action. The
    /// open overlays and the edited text field take a key first, then the navigation action the
    /// bindings give it (`nav_key`), and then the flat layer's focused control.
    fn focused_key(&mut self, key: Key) -> Option<KeyResponse<Action>> {
        if self.input_tab_key(key)
            || self.bug_key(key)
            || (self.features.sheet.is_none() && self.table_overlay_key(key))
            || (self.features.sheet.is_none() && self.catalog_key(key))
            || (self.layer.edited_id().is_some() && self.field_key(key))
        {
            return Some(KeyResponse::Handled);
        }
        self.nav_key(key).or_else(|| self.layer_key(key))
    }

    /// The flat layer's keys: Tab walks its controls in tree order, the focused list or menu,
    /// slider or scroll area takes the arrows (`control_key`), and Return presses the focused
    /// control.
    pub(in crate::client) fn layer_key(&mut self, key: Key) -> Option<KeyResponse<Action>> {
        if key.code == KeyCode::Tab {
            self.routes.row_focus = None;
            self.layer
                .move_focus(!key.modifiers.shift, self.features.layer_open);
            self.reveal_layer_focus();
            return Some(KeyResponse::Handled);
        }
        if let Some(response) = self.control_key(key) {
            return Some(response);
        }
        if key.phase == KeyPhase::Down && key.code == KeyCode::Enter {
            return self
                .layer
                .focused_press(self.features.layer_open)
                .map(KeyResponse::Action);
        }
        None
    }

    /// The use the focused control has for a move or scroll key: the focused list or menu moves
    /// its highlight (`Layer::navigate`), a slider takes the left and right keys, and the scroll
    /// area that holds the focus scrolls. A slider or scroll area already at its end in that
    /// direction leaves the key, so that a move key goes on to the nearest target.
    pub(in crate::client) fn control_key(&mut self, key: Key) -> Option<KeyResponse<Action>> {
        match self.layer.navigate(&key, self.features.layer_open) {
            Navigation::Press(action) => return Some(KeyResponse::Action(action)),
            Navigation::Moved => return Some(KeyResponse::Handled),
            Navigation::Ignored => {}
        }
        let arrow = match key.code {
            KeyCode::ArrowLeft => Some(false),
            KeyCode::ArrowRight => Some(true),
            _ => None,
        };
        if let Some(up) = arrow
            && self
                .layer
                .focused_slider(self.features.layer_open)
                .is_some()
        {
            return self.nudge(up).map(KeyResponse::Action);
        }
        self.scroll_key(key).then_some(KeyResponse::Handled)
    }

    /// Up, Down and Return while a searchable catalog prompt (card name or creature type) is
    /// open: arrows move the highlighted row among the filtered entries, and Return picks the
    /// highlighted entry (or confirms when that entry is already chosen).
    fn catalog_key(&mut self, key: Key) -> bool {
        use game_hud::prompts::catalog;
        use vellum_protocol::prompt::{ButtonId, Click, ShapeBody};

        if self.features.screen != app_screens::screens::Screen::Game
            || !self.show.settled()
            || self.features.prompts.waiting_for_reply()
        {
            return false;
        }
        let Some(prompt) = self.features.prompts.current() else {
            return false;
        };
        if !catalog::is_searchable(prompt) {
            return false;
        }
        let ShapeBody::Catalog {
            entries, chosen, ..
        } = &prompt.body
        else {
            return false;
        };
        let query = self.layer.fields().get(catalog::FIELD).text;
        let matched = catalog::matching(&query, &self.format_all(entries), self.words());
        match key.code {
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let down = key.code == KeyCode::ArrowDown;
                let count = matched.len();
                if self.update_catalog(&catalog::Message::Highlight { down, count }) {
                    self.show_screen();
                }
                true
            }
            KeyCode::Enter => {
                if key.phase != KeyPhase::Down {
                    return true;
                }
                let highlight = self
                    .catalog_highlight()
                    .min(matched.len().saturating_sub(1));
                let Some(&entry_index) = matched.get(highlight) else {
                    return true;
                };
                let index = u16::try_from(entry_index).unwrap_or(u16::MAX);
                let confirm_ready = *chosen == Some(index)
                    && prompt
                        .buttons
                        .iter()
                        .any(|button| button.id == ButtonId::Confirm && button.enabled);
                if confirm_ready {
                    self.click(Click::Button {
                        button: ButtonId::Confirm,
                    });
                } else {
                    self.click(Click::Entry { index });
                }
                true
            }
            _ => false,
        }
    }

    /// A key no focused element took: the declared shortcuts of the features shown, then
    /// Escape closing the sheet or menu drawn over the rest, then the shortcuts every screen
    /// answers (`features::keys`).
    fn shortcut(&mut self, key: Key) -> Option<KeyResponse<Action>> {
        if let Some(response) = self.declared_shortcut(key, Reach::Shown) {
            return Some(response);
        }
        if let Some(action) = self.layer.dismiss_press(&key, self.features.layer_open) {
            return Some(KeyResponse::Action(action));
        }
        self.declared_shortcut(key, Reach::App)
    }

    /// The press that moves the focused slider's level up a step, or down one if not `up`,
    /// as the left and right keys move a focused range input; `None` with no slider focused
    /// or at the end it would move past.
    fn nudge(&self, up: bool) -> Option<Action> {
        let action = self.layer.focused_slider(self.features.layer_open)?;
        let level = slider_level(&action)?;
        let to = if up {
            level.saturating_add(STEP).min(100)
        } else {
            level.saturating_sub(STEP)
        };
        (to != level).then(|| slider_to(&action, to)).flatten()
    }
}
