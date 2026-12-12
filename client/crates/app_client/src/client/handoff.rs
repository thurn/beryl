//! The state one version of the library hands to the next when the app updates itself while
//! it runs. The host swaps the library, and the new version starts from nothing but its files
//! on disk, so without this a player on the start screen would see the deck, the AI effort and
//! the seed they had set go back to their defaults and keyboard focus move to the first
//! control.
//!
//! The handoff is a JSON object, which the host passes unchanged from the old library's
//! `vellum_client_handoff` to the new one's `VellumConfig`. The client core writes the screen,
//! the start screen's form and the name of the focused element. The host's feed adds what the
//! core does not hold, such as the music track and its position (`vellum_host::Feed::handoff`).
//! A reader ignores fields it does not know and keeps its defaults for fields that are missing
//! or of the wrong type, so that any two versions can hand off to each other.

use app_screens::screens::{Screen, start};
use serde_json::{Map, Value, json};

use super::Client;

/// The screens a handoff can reopen. The game comes back from the session, which resumes it,
/// and the manual table's lobby and table need the lobby's session, so those are left to it.
const REOPENED: [Screen; 3] = [Screen::Start, Screen::Gallery, Screen::Testing];

impl Client {
    /// What this client hands to the next version of the library: the screen, the start
    /// screen's new-game form and the name of the focused element.
    #[must_use]
    pub fn handoff(&self) -> Value {
        let form = self.features.start_form();
        let mut handoff = Map::new();
        handoff.insert("screen".to_owned(), json!(self.features.screen.name()));
        let form = json!({
            "deck": form.deck,
            "opponentDeck": form.opponent_deck,
            "commander": form.commander,
            "commanderGame": form.format == start::FormatPick::Commander,
            "opponents": form.opponents,
            "effort": form.effort,
            "fair": form.fair,
            "seed": form.seed,
        });
        handoff.insert("start".to_owned(), form);
        if let Some(name) = self.focused_name() {
            handoff.insert("focus".to_owned(), json!(name));
        }
        if let Some(menu) = self.menu_handoff() {
            handoff.insert("menu".to_owned(), menu);
        }
        self.handoff_table(&mut handoff);
        Value::Object(handoff)
    }

    /// Takes over the state the previous version of the library handed over (`handoff`), before
    /// the first frame. Fields it does not know are ignored, and a missing field leaves what it
    /// would set at its default.
    pub fn apply_handoff(&mut self, handoff: &Value) {
        let Some(handoff) = handoff.as_object() else {
            return;
        };
        // A late library handoff cannot displace an actual game or
        // reissue an invite while the session already owns a table.
        if self.features.resuming()
            || self.game_in_progress()
            || self.table_connected()
            || (self.screen() == Screen::Game && self.views != 0)
            || matches!(self.screen(), Screen::Table | Screen::Lobby)
        {
            return;
        }
        let defaults = self.features.start_form();
        if self.views == 0
            && self.screen() == Screen::Game
            && (handoff.contains_key("start") || handoff.contains_key("menu"))
        {
            self.open_destination(Screen::Start);
        }
        if let Some(form) = handoff.get("start").filter(|form| form.is_object()) {
            self.restore_form(form);
        }
        let screen = (handoff.get("screen").and_then(Value::as_str))
            .and_then(|name| REOPENED.into_iter().find(|screen| screen.name() == name));
        if let Some(screen) = screen
            && screen != self.features.screen
        {
            self.update_start(&start::Message::Open(screen));
        }
        self.features.handoff_focus = (handoff.get("focus").and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        let configured = self.features.start_form() != defaults
            || self.features.handoff_focus.as_deref() == Some(start::SEED);
        self.restore_menu(handoff, configured);
        self.reopen_table(handoff);
        self.show_screen();
    }

    /// Sets the new-game form from a handoff's `start` object, keeping the current value of
    /// each control it does not give.
    fn restore_form(&mut self, given: &Value) {
        let mut form = self.features.start_form();
        if let Some(deck) = given.get("deck").and_then(Value::as_str) {
            deck.clone_into(&mut form.deck);
        }
        if let Some(deck) = given.get("opponentDeck").and_then(Value::as_str) {
            deck.clone_into(&mut form.opponent_deck);
        }
        if let Some(deck) = given.get("commander").and_then(Value::as_str) {
            deck.clone_into(&mut form.commander);
        }
        if let Some(commander) = given.get("commanderGame").and_then(Value::as_bool) {
            form.format = if commander {
                start::FormatPick::Commander
            } else {
                start::FormatPick::Constructed
            };
        }
        if let Some(opponents) = given.get("opponents").and_then(Value::as_u64) {
            form.opponents = u8::try_from(opponents).unwrap_or(u8::MAX);
        }
        if let Some(effort) = given.get("effort").and_then(Value::as_u64) {
            form.effort = u8::try_from(effort).unwrap_or(u8::MAX);
        }
        if let Some(fair) = given.get("fair").and_then(Value::as_bool) {
            form.fair = fair;
        }
        if let Some(seed) = given.get("seed").and_then(Value::as_str) {
            seed.clone_into(&mut form.seed);
        }
        let mut field = self.layer.field(start::SEED);
        if field.text != form.seed {
            field.text.clone_from(&form.seed);
            field.caret = u32::try_from(form.seed.len()).unwrap_or(u32::MAX);
            field.selection = None;
            self.layer.set_field(start::SEED, field);
        }
        self.update_start(&start::Message::Restore(form));
    }

    /// The name of the flat-layer element keyboard focus is on, if any.
    fn focused_name(&self) -> Option<&str> {
        let id = self
            .focus()
            .map(|focus| focus.id)
            .or_else(|| self.layer.focused())?;
        self.layer.name_of(id).filter(|name| !name.is_empty())
    }

    /// Gives the focus to a field waiting for the screen to show it (`focus_after_show`), or to
    /// the element a handoff named. Called each time the screen is shown. The handed-off name is
    /// forgotten once a screen has been shown, so that focus never jumps there later.
    pub(super) fn focus_waiting(&mut self) {
        if let Some(field) = self.features.focus_after_show.take() {
            self.layer.focus_field(field);
        }
        if !self.layer.showing() {
            return;
        }
        let Some(name) = self.features.handoff_focus.take() else {
            return;
        };
        if let Some(id) = self.layer.screen_element(&name) {
            self.layer.focus(Some(id));
        }
    }
}
