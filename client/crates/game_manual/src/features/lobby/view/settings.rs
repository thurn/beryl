//! The lobby's game settings: the host's fields and the guest's summary, and who plays first.

use super::{BODY, Fit, LABEL, LobbyIn, Message, PANEL_LABEL, say, section};
use beryl_messages::Msg;
use beryl_protocol::ipc::LobbyView;
use game_table::words::Words;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Border, Element, Position, column, row, text};
use kit_ui::widgets::{FieldState, button, field};

use crate::manual::lobby::{STARTING_HAND_SIZE, STARTING_LIFE, asked_settings, unreadable};

/// The width of a game setting's number field.
const NUMBER_WIDTH: f32 = size::LOBBY_NUMBER_WIDTH;

/// A desktop game setting's label `label` over `control`, as the web's label holds its field
/// (`.lobby-panel label:has(input, select)`): the label's words are at least as wide as the
/// control, and stand the control's height and the gap above it taller than their line, with
/// the control in the bottom of that room.
fn labelled(label: &str, control: Element) -> Element {
    let height = control.style.height.unwrap_or_default();
    let mut words = text(label).style(PANEL_LABEL).color(color::TEXT_DIM);
    words.style.min_width = control.style.width;
    words.style.padding = [0.0, 0.0, size::LOBBY_LABEL_GAP + height, 0.0];
    let control = control
        .position(Position::Absolute)
        .inset([None, None, Some(0.0), Some(0.0)]);
    column().name(label).child(words).child(control)
}

/// A desktop game setting's field, as `.lobby-panel input` draws it: 16-point words in a box
/// padded 7 points above and below and 10 at the sides.
fn setting_field(name: &str, state: &FieldState, width: f32) -> Element {
    let mut setting = field(name, state);
    // An empty field shows the setting in force, which the web's field holds as its value, so
    // it is drawn in the value's color rather than faint.
    setting.style.color = Some(color::TYPE);
    setting.style.text = type_style::LOBBY_SETTING;
    let (y, x) = (size::LOBBY_SETTING_PADDING_Y, size::LOBBY_SETTING_PADDING_X);
    setting.style.padding = [y, x, y, x];
    setting.style.width = Some(width);
    setting.style.height = Some(size::LOBBY_SETTING_HEIGHT);
    setting
}

/// The host's game settings (`GameSettings.tsx`): a field for the starting life and one for the
/// starting hand size, each showing the setting while it is empty, and 'Save settings', which
/// is enabled while the fields ask for a change. A field that holds something other than a
/// number of its kind is drawn in ember. Who plays first is shown, not chosen: a solo table has
/// one seat, and a hosted table, which would have two, is not built yet.
pub(super) fn fields(view: &LobbyView, input: &LobbyIn, fit: Fit) -> Element {
    let current = view.settings;
    let words = input.words;
    let mut life = input.fields.get(STARTING_LIFE);
    let mut hand = input.fields.get(STARTING_HAND_SIZE);
    life.placeholder = current.starting_life.to_string();
    hand.placeholder = current.starting_hand_size.to_string();
    let change = asked_settings(current, &life.text, &hand.text)
        .ok()
        .flatten();
    let save = button(&say(words, Msg::screen_lobby_save_settings()))
        .enabled(change.is_some())
        .on_press(Message::SaveSettings(change));
    if fit == Fit::Regular {
        // `.lobby-actions`: the two fields, who plays first and 'Save settings' in one row,
        // along its bottom.
        let controls = row()
            .name("game fields")
            .wrap(true)
            .gap(size::LOBBY_SECTION_GAP)
            .align_items(Align::End)
            .child(settings_number(
                &say(words, Msg::screen_lobby_starting_life()),
                STARTING_LIFE,
                &life,
                unreadable::<i32>(&life.text),
            ))
            .child(settings_number(
                &say(words, Msg::screen_lobby_starting_hand_size()),
                STARTING_HAND_SIZE,
                &hand,
                unreadable::<u16>(&hand.text),
            ))
            .child(first_box(view, words))
            .child(save);
        return fit
            .section(&say(words, Msg::screen_lobby_game()), words)
            .child(controls);
    }
    let fields = (fit.group("game fields"))
        .gap(space::L)
        .align_items(match fit {
            Fit::Regular => Align::Center,
            Fit::Column(_) => Align::Start,
        })
        .child(number(
            &say(words, Msg::screen_lobby_starting_life()),
            STARTING_LIFE,
            &life,
            unreadable::<i32>(&life.text),
            fit,
        ))
        .child(number(
            &say(words, Msg::screen_lobby_starting_hand_size()),
            STARTING_HAND_SIZE,
            &hand,
            unreadable::<u16>(&hand.text),
            fit,
        ));
    section(&say(words, Msg::screen_lobby_game()), words)
        .child(fields)
        .child(first(view, words))
        .child(fit.action(save.align_self(Align::Start)))
}

/// A desktop game setting's label over its number field `name`, holding `state`, drawn in ember
/// if `wrong`.
fn settings_number(label: &str, name: &str, state: &FieldState, wrong: bool) -> Element {
    let mut number = setting_field(name, state, size::LOBBY_SETTING_WIDTH);
    if wrong {
        number.style.border = Some(Border::uniform(color::EMBER, size::FIELD_BORDER));
        number.style.color = Some(color::EMBER);
    }
    labelled(label, number)
}

/// Who plays first on the desktop: 'First' over a box showing it, in the look of the web's
/// `select`. It is shown, not chosen, as `settings` says.
fn first_box(view: &LobbyView, words: &Words) -> Element {
    let name = first_name(view, words);
    let mut shown = Element::new(Role::Region).name(&name);
    shown.text = Some(name);
    shown.style.text = type_style::LOBBY_SETTING;
    shown.style.color = Some(color::TYPE);
    let (y, x) = (size::LOBBY_SETTING_PADDING_Y, size::LOBBY_SETTING_PADDING_X);
    shown.style.padding = [y, x, y, x];
    shown.style.width = Some(size::LOBBY_FIRST_WIDTH);
    shown.style.height = Some(size::LOBBY_SETTING_HEIGHT);
    shown.style.background = Some(color::SURFACE_SUNK);
    shown.style.border = Some(Border::uniform(color::METAL, size::FIELD_BORDER));
    shown.style.radius = size::FIELD_RADIUS;
    labelled(&say(words, Msg::screen_lobby_first()), shown)
}

/// A game setting's label and number field `name`, holding `state`, drawn in ember if `wrong`,
/// at least a finger's height on a phone.
fn number(label: &str, name: &str, state: &FieldState, wrong: bool, fit: Fit) -> Element {
    let mut number = fit.least(field(name, state));
    number.style.width = Some(NUMBER_WIDTH);
    if wrong {
        number.style.border = Some(Border::uniform(color::EMBER, size::BORDER));
        number.style.color = Some(color::EMBER);
    }
    row()
        .name(label)
        .gap(size::LOBBY_ROW_GAP)
        .align_items(Align::Center)
        .child(text(label).style(LABEL).color(color::TEXT_DIM))
        .child(number)
}

/// The game settings as a guest sees them (`GameSettingsSummary`).
pub(super) fn summary(view: &LobbyView, fit: Fit, words: &Words) -> Element {
    let settings = view.settings;
    let line = |message: Msg| text(&say(words, message)).style(BODY).color(color::TYPE);
    fit.section(&say(words, Msg::screen_lobby_game()), words)
        .child(line(Msg::screen_lobby_starting_life_is(
            settings.starting_life.to_string(),
        )))
        .child(line(Msg::screen_lobby_starting_hand_size_is(
            settings.starting_hand_size.to_string(),
        )))
        .child(first(view, words))
}

/// Who plays first: the named seat, or by default a roll, or after a game the loser's choice.
fn first(view: &LobbyView, words: &Words) -> Element {
    text(&say(
        words,
        Msg::screen_lobby_first_is(first_name(view, words)),
    ))
    .style(BODY)
    .color(color::TYPE)
}

/// The name of who plays first: the named seat, or by default a roll, or after a game the
/// loser's choice.
fn first_name(view: &LobbyView, words: &Words) -> String {
    match view.settings.first {
        Some(first) => (view.seats.iter())
            .find(|seat| seat.seat == first)
            .and_then(|seat| seat.name.clone())
            .unwrap_or_else(|| say(words, Msg::screen_lobby_guest())),
        None if view.last_winner.is_some() => say(words, Msg::screen_lobby_loser_chooses()),
        None => say(words, Msg::screen_lobby_roll()),
    }
}
