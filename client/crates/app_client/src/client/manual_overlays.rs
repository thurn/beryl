//! What the manual table shows over itself, on the client's side (docs/manual-multiplayer.md,
//! "The command list", "Prompts for numbers and text", "The log, undo and rewind"): opening
//! the command list, the ask prompt, the token search and the library order tray, the keys
//! they take while open (Escape closes, Return runs or confirms, the arrows move the
//! highlight), their presses, the store's answers to a token search, the custom token form,
//! binding a key to a command from the command list, and the log's undo and rewind. At most one
//! of these is open at a time; opening one closes the others.

use vellum_messages::Msg;
use vellum_protocol::ipc::decks::CardSearchHit;
use vellum_protocol::protocol::table_action::Card;
use vellum_protocol::protocol::{ObjectId, Side};

use super::Client;
use crate::command::Request;
use game_manual::features::{
    ask::Message as AskMessage,
    library_order,
    palette::Message as PaletteMessage,
    table::Message as TableMessage,
    tokens::{Highlight, Message as TokenMessage},
};
use game_manual::manual::Target;
use game_manual::manual::ask::{self, Ask, Confirmed};
use game_manual::manual::bindings::{Bindings, binding_for};
use game_manual::manual::commands::{self, COMMANDS};
use game_manual::manual::menus;
use game_manual::manual::order::LibraryOrder;
use game_manual::manual::palette::{self, Palette, RESET};
use game_manual::manual::tokens::{
    self, Choice, CustomField, CustomToken, TokenChoice, TokenSearch,
};
use kit_ui::input::{Key, KeyCode, KeyPhase};
use kit_ui::widgets::FieldState;

impl Client {
    /// Opens the command list acting on `target`, with its field empty and focused, and with
    /// the row that resets the keys at its top if `settings`.
    pub(super) fn open_palette(&mut self, target: Target, settings: bool) {
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        let words = self.words().clone();
        let palette = Palette::open(target, view, &self.table_context(), settings, &words);
        let field = palette::field_name(&words);
        self.over(&field, FieldState::default());
        self.update_palette(&PaletteMessage::Open(palette));
        self.show_screen();
        self.layer.focus_field(&field);
    }

    /// Opens the ask prompt of the command at `index` of `COMMANDS` acting on `target`.
    pub(super) fn open_ask(&mut self, index: u16, target: Target) {
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        if let Some(ask) = Ask::open(index, target, view, self.words()) {
            self.show_ask(ask);
        }
    }

    /// Opens the token search of the command at `index` of `COMMANDS`, whose token is made face
    /// down if `face_down`.
    pub(super) fn open_tokens(&mut self, index: u16, face_down: bool) {
        let field = tokens::search_field(self.words());
        self.over(&field, FieldState::default());
        self.update_tokens(&TokenMessage::Open(TokenSearch::open(index, face_down)));
        self.show_screen();
        self.layer.focus_field(&field);
    }

    /// Opens the library order tray for `cards`, the top card first, going onto `side`'s
    /// library: what putting several cards on a library at once opens.
    pub fn order_library(&mut self, side: Side, cards: Vec<ObjectId>) {
        self.over("", FieldState::default());
        self.update_order(&library_order::Message::Open(LibraryOrder::new(
            side, cards,
        )));
        self.show_screen();
    }

    /// Closes whatever the table shows over itself, and starts the field named `field` holding
    /// `state`.
    fn over(&mut self, field: &str, state: FieldState) {
        self.features.clear_menu();
        self.features.close_overlay();
        self.layer.focus(None);
        if !field.is_empty() {
            self.layer.set_field(field, state);
        }
    }

    /// Shows `ask` in the dock, its field holding its starting text, selected and focused.
    pub(super) fn show_ask(&mut self, ask: Ask) {
        self.over(&ask.field, ask.field_state());
        let name = ask.field.clone();
        self.update_ask(&AskMessage::Open(ask));
        self.show_screen();
        self.layer.focus_field(&name);
    }

    /// What the command list's field holds.
    fn palette_query(&self) -> String {
        let field = palette::field_name(self.words());
        self.layer.fields().get(&field).text
    }

    /// Keeps what the command list's or the token search's field holds as its query, and asks
    /// the store for tokens matching a token search's new query.
    pub(super) fn follow_table_query(&mut self) {
        if self.features.palette().is_some() {
            self.update_palette(&PaletteMessage::Query(self.palette_query()));
        }
        if self.features.tokens().search.is_some() {
            let field = tokens::search_field(self.words());
            self.update_tokens(&TokenMessage::Query(self.layer.fields().get(&field).text));
        }
    }

    /// The store found `hits` for the token search's `text`.
    pub(super) fn take_token_hits(&mut self, text: String, hits: Vec<CardSearchHit>) {
        if self.update_tokens(&TokenMessage::Found(text, hits)) {
            self.show_screen();
        }
    }

    pub(super) fn close_table_overlay(&mut self) {
        self.features.close_overlay();
        self.layer.focus(None);
        self.show_screen();
    }

    /// A key while the command list, ask prompt, token search or order tray is open: Escape
    /// closes it, Return runs the highlighted row (its shifted form with Shift), confirms the
    /// prompt or finishes the order, the up and down keys move a list's highlight, and the left
    /// and right keys move the tray's highlighted card. Returns whether the key means nothing
    /// else; every other key goes on to the focused field.
    pub(super) fn table_overlay_key(&mut self, key: Key) -> bool {
        if !self.features.overlay_open() || key.phase == KeyPhase::Up {
            return false;
        }
        let first = key.phase == KeyPhase::Down;
        if self
            .features
            .palette()
            .as_ref()
            .is_some_and(|open| open.capturing)
        {
            if first {
                self.capture_key(key);
            }
            return true;
        }
        let shift = key.modifiers.shift;
        match key.code {
            KeyCode::Escape => {
                if first {
                    self.close_table_overlay();
                }
            }
            KeyCode::Enter => {
                if !first {
                    return true;
                }
                if let Some(open) = self.features.palette() {
                    if key.modifiers.alt {
                        self.start_capture();
                    } else {
                        self.run_palette_row(open.highlight, shift);
                    }
                } else if self.features.ask().is_some() {
                    self.confirm_ask();
                } else if let Some(open) = &self.features.tokens().search {
                    self.choose_token(open.highlight, shift);
                } else if self.features.tokens().custom.is_some() {
                    self.create_custom(shift);
                } else if self.features.table().quitting {
                    self.dispatch(&kit_ui::element::Action::new(TableMessage::Quit));
                } else {
                    self.update_order(&library_order::Message::Done);
                    self.show_screen();
                }
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown
                if self.features.palette().is_some() || self.features.tokens().search.is_some() =>
            {
                let down = key.code == KeyCode::ArrowDown;
                let view = self.show.latest().map(|update| &update.view);
                if let Some(open) = self.features.palette() {
                    let count = open.matched(&self.palette_query(), self.words()).len();
                    self.update_palette(&PaletteMessage::Highlight { down, count });
                } else if let Some(view) = view {
                    let words = self.words().clone();
                    (self.features).highlight_token(Highlight {
                        down,
                        view,
                        words: &words,
                    });
                }
                self.show_screen();
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight if self.features.order().is_some() => {
                self.update_order(&library_order::Message::Nudge(
                    key.code == KeyCode::ArrowRight,
                ));
                self.show_screen();
            }
            _ => return false,
        }
        true
    }

    /// Runs the `at`th row the command list shows, or its shifted form if `shift`, and closes
    /// the list.
    pub(super) fn run_palette_row(&mut self, at: usize, shift: bool) {
        let Some(open) = self.features.palette() else {
            return;
        };
        let query = self.palette_query();
        let Some(row) = (open.matched(&query, self.words()).get(at)).map(|row| (*row).clone())
        else {
            return;
        };
        if row.command == RESET {
            let mut bindings = Bindings::from_input(&self.settings.input);
            bindings.reset();
            self.settings.input = bindings.into_input();
            self.bindings_changed(palette::reset_notice(self.words()));
            return;
        }
        self.update_palette(&PaletteMessage::Reset);
        self.layer.focus(None);
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        let command = &COMMANDS[usize::from(row.command)];
        let act = menus::act(command, row.target, view, &self.table_context(), shift);
        self.give(act, row.target, shift);
        self.show_screen();
    }

    /// Confirms the ask prompt with what its field holds: opens the command's next prompt, or
    /// sends what the command makes and closes the prompt. Nothing while the field holds no
    /// value.
    pub(super) fn confirm_ask(&mut self) {
        let Some(ask) = self.features.ask() else {
            return;
        };
        let text = self.layer.fields().get(&ask.field).text;
        self.confirm_ask_with(&text);
    }

    pub(super) fn ask_suggestion(&mut self, at: u8) {
        let suggested = self
            .features
            .ask()
            .as_ref()
            .and_then(|ask| ask::suggestions(ask, self.words()))
            .and_then(|names| names.into_iter().nth(usize::from(at)));
        if let Some(name) = suggested {
            self.confirm_ask_with(&name);
        }
    }

    /// Confirms the ask prompt as if its field held `text`.
    fn confirm_ask_with(&mut self, text: &str) {
        let Some(ask) = self.features.ask().clone() else {
            return;
        };
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        match ask.confirm(text, view, self.words()) {
            Some(Confirmed::Next(next)) => self.show_ask(*next),
            Some(Confirmed::Send(actions)) => {
                self.update_ask(&AskMessage::Reset);
                self.layer.focus(None);
                self.send_table(actions);
                self.show_screen();
            }
            Some(Confirmed::Answer(answer)) => {
                self.update_ask(&AskMessage::Reset);
                self.layer.focus(None);
                self.send_answer(answer);
                self.show_screen();
            }
            None => {}
        }
    }

    /// The ask prompt's plus, or its minus if not `up`: the field takes the next value.
    pub(super) fn step_ask(&mut self, up: bool) {
        let Some(ask) = self.features.ask() else {
            return;
        };
        let name = ask.field.clone();
        let text = self.layer.fields().get(&name).text;
        let Some(next) = ask.step(&text, if up { 1 } else { -1 }) else {
            return;
        };
        let end = u32::try_from(next.len()).unwrap_or(0);
        let state = FieldState {
            text: next,
            caret: end,
            selection: None,
            placeholder: String::new(),
        };
        // The field's editor keeps its own text while it is focused, so it takes the new value
        // by being focused again.
        self.layer.focus(None);
        self.layer.set_field(&name, state);
        self.show_screen();
        self.layer.focus_field(&name);
    }

    /// Makes the token of the `at`th row of the token search, face down if `shift` or if the
    /// search was opened so, and closes the search; the custom token's row asks for its name.
    pub(super) fn choose_token(&mut self, at: usize, shift: bool) {
        let Some(open) = self.features.tokens().search.clone() else {
            return;
        };
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        let face_down = shift || open.face_down;
        match open.choices(view, self.words()).get(at) {
            Some(Choice::Token { token, .. }) => {
                let card = Card::Token {
                    name: token.name.clone(),
                    scryfall_id: token.scryfall_id.clone(),
                };
                let choice = TokenChoice { card, note: None };
                self.make_token(open.command, &choice, face_down);
            }
            Some(Choice::Custom) => self.open_custom(open.command, face_down),
            None => {}
        }
    }

    /// Sends the action of the token command at `command` of `COMMANDS` that makes `choice`,
    /// face down if `face_down`, and closes the token search or custom token form.
    fn make_token(&mut self, command: u16, choice: &TokenChoice, face_down: bool) {
        let Some(view) = self.show.latest().map(|update| &update.view) else {
            return;
        };
        let command = &COMMANDS[usize::from(command)];
        let actions =
            commands::actions_with(command, Target::Table, view, &choice.values(face_down));
        self.update_tokens(&TokenMessage::Reset);
        self.layer.focus(None);
        self.send_table(actions);
        self.show_screen();
    }

    /// Opens the custom token form for the token search's command at `command`, its fields
    /// empty and its name focused, making the token face down if `face_down`.
    fn open_custom(&mut self, command: u16, face_down: bool) {
        let name = CustomField::Name.label(self.words());
        self.over(&name, FieldState::default());
        for field in CustomField::ALL {
            let label = field.label(self.words());
            self.layer.set_field(&label, FieldState::default());
        }
        self.update_tokens(&TokenMessage::Custom(CustomToken::open(command, face_down)));
        self.show_screen();
        self.layer.focus_field(&name);
    }

    /// Makes the token the custom token form describes, face down if `shift` or if the search
    /// was opened so; nothing while the form describes none.
    pub(super) fn create_custom(&mut self, shift: bool) {
        let Some(form) = self.features.tokens().custom.clone() else {
            return;
        };
        if let Some(choice) = form.choice(self.layer.fields(), self.words()) {
            self.make_token(form.command, &choice, shift || form.face_down);
        }
    }

    /// Option+Return in the command list: it waits for a key to bind to the highlighted row's
    /// command, with the field no longer taking keys. Nothing on the row that resets the keys,
    /// which no key can be bound to.
    fn start_capture(&mut self) {
        let Some(open) = self.features.palette() else {
            return;
        };
        let query = self.palette_query();
        let bindable = (open.matched(&query, self.words()).get(open.highlight))
            .is_some_and(|row| row.command != RESET);
        if !bindable {
            return;
        }
        self.update_palette(&PaletteMessage::Capture(true));
        self.layer.focus(None);
        self.show_screen();
    }

    /// A key while the command list waits for one: Escape stops waiting, and a key with a name
    /// in a binding is bound to the highlighted row's command, taking it from any command that
    /// had it. A modifier alone keeps the list waiting.
    fn capture_key(&mut self, key: Key) {
        if key.code == KeyCode::Escape {
            self.stop_capture(None);
            return;
        }
        let Some(binding) = binding_for(&key, self.mac()) else {
            return;
        };
        let Some(open) = self.features.palette() else {
            return;
        };
        let query = self.palette_query();
        let Some(row) = open
            .matched(&query, self.words())
            .get(open.highlight)
            .map(|row| row.command)
        else {
            return;
        };
        let Some(command) = COMMANDS.get(usize::from(row)) else {
            return;
        };
        let mac = self.mac();
        let mut bindings = Bindings::from_input(&self.settings.input);
        let displaced = bindings.bind(command, &binding, mac);
        self.settings.input = bindings.into_input();
        let label = displaced
            .as_deref()
            .and_then(commands::command)
            .map(|(_, command)| command.label_text(self.words()));
        let notice = self
            .words()
            .format(&label.map_or_else(Msg::screen_shortcut_saved, Msg::screen_shortcut_lost));
        self.stop_capture(Some(notice));
    }

    /// Stops waiting for a key to bind; a binding made says so in `notice`, and the bindings
    /// are saved.
    pub(super) fn stop_capture(&mut self, notice: Option<String>) {
        self.update_palette(&PaletteMessage::Capture(false));
        if let Some(notice) = notice {
            self.bindings_changed(notice);
        } else {
            self.show_screen();
            self.layer.focus_field(&palette::field_name(self.words()));
        }
    }

    /// The player's bindings changed: the command list shows `notice` and the rows' new keys,
    /// its field takes keys again, and the settings are saved.
    fn bindings_changed(&mut self, notice: String) {
        let context = self.table_context();
        let words = self.words().clone();
        let view = self.show.latest().map(|update| &update.view);
        let rows = view.map(|view| {
            let mut rebuilt = self.features.palette().clone();
            if let Some(open) = &mut rebuilt {
                open.refresh(view, &context, &words);
            }
            rebuilt
        });
        if let Some(Some(mut open)) = rows {
            open.notice = Some(notice);
            self.update_palette(&PaletteMessage::Open(open));
        }
        self.requests
            .push_back(Request::SaveSettings(self.settings.clone()));
        self.show_screen();
        self.layer.focus_field(&palette::field_name(self.words()));
    }

    /// Puts the order tray's cards on the library in its order and closes it.
    pub(super) fn order_done(&mut self, order: &LibraryOrder) {
        if let Some(view) = self.show.latest().map(|update| &update.view) {
            let actions = order.actions(view);
            self.send_table(actions);
        }
    }
}
