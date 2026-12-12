//! Only the session can change a seat, start a game or accept new settings.
//! The card presents the latest snapshot and keeps edits local until Save.

mod decks;

use super::{LobbyIn, Message, Page, counts, say, settings, summary};
use crate::manual::lobby::{
    ASSISTS, STARTING_HAND_SIZE, STARTING_LIFE, asked_settings, assist_label, hosting, own,
    toggled, unreadable,
};
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Align, Element, column, row, text};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::icons;
use vellum_messages::Msg;
use vellum_protocol::ipc::LobbyView;

fn line(value: &str) -> Element {
    text(value)
        .style(type_style::AMETHYST_HELP)
        .color(color::AMETHYST_TEXT)
        .min_width(0.0)
        .shrink(0.0)
}

fn action(card: Card, name: &str) -> Element {
    card.action(name)
        .height(size::AMETHYST_ROW)
        .style(type_style::AMETHYST_LABEL)
}

fn pair(card: Card, left: Element, right: Element) -> Element {
    if card.stacked() {
        return column().gap(space::S).shrink(0.0).children([left, right]);
    }
    row()
        .gap(space::M)
        .shrink(0.0)
        .child(left.grow(1.0).basis(0.0))
        .child(right.grow(1.0).basis(0.0))
}

pub(super) fn render(input: &LobbyIn) -> Element {
    let words = input.words;
    let label = |msg: Msg| say(words, msg);
    let card = Card::fit(input.window, input.column.is_some());
    let lobby = input.lobby;
    let overview = lobby.page == Page::Overview;
    let close = if overview {
        amethyst::icon(icons::CLOSE, &label(Msg::screen_lobby_leave()))
            .on_press(Message::ConfirmLeave)
    } else {
        amethyst::icon(icons::CLOSE, &label(Msg::screen_close())).on_press(Message::Back)
    };
    let mut body = card.body();
    let mut footer = None;
    let mut title = Msg::screen_lobby_table();
    if lobby.page == Page::ConfirmLeave {
        body = body
            .child(
                line(&label(Msg::screen_lobby_confirm_leave())).style(type_style::AMETHYST_SECTION),
            )
            .child(
                card.action(&label(Msg::table_entry_cancel()))
                    .on_press(Message::Back),
            )
            .child(
                card.action(&label(Msg::screen_lobby_leave()))
                    .on_press(Message::Leave),
            );
    } else if let Some(view) = input.view {
        match lobby.shown() {
            Page::Overview => {
                body = overview_body(card, input, view);
                footer = Some(super::start(view, words, |name| card.action(name)));
            }
            Page::Assists => {
                title = Msg::screen_lobby_assists();
                for assist in ASSISTS {
                    let name = label(assist_label(assist));
                    body = body.child(
                        amethyst::checkbox(&name, view.assists.contains(&assist))
                            .on_press(Message::ChangeLobby(toggled(view, assist))),
                    );
                }
            }
            Page::Game => {
                title = Msg::screen_lobby_game();
                (body, footer) = game(card, input, view);
            }
            Page::Deck(panel) => (title, body, footer) = decks::library(card, input, panel),
            Page::Review(_, index) => (title, body, footer) = decks::review(card, input, index),
            Page::PasteFromList => (title, body, footer) = decks::paste(card, input),
            Page::Sideboard => (title, body, footer) = decks::sideboard(card, view, words),
            Page::ImportError => {
                title = Msg::screen_lobby_import();
                if let Some(error) = &lobby.deck_error {
                    body = body.child(line(&words.format(error)).color(color::AMETHYST_HEADING));
                }
                footer = Some(
                    card.action(&label(Msg::screen_back()))
                        .on_press(Message::Back),
                );
            }
            Page::ConfirmLeave => unreachable!(),
        }
    }
    if let Some(error) = &lobby.link_error {
        body = body.child(line(error).color(color::AMETHYST_HEADING));
    }
    if let Some(error) = &lobby.error {
        body = body.child(line(&words.format(error)).color(color::AMETHYST_HEADING));
    }
    card.assemble(
        card.header(&label(title), close),
        body,
        footer.map(|button| card.footer([button])),
    )
    .name("lobby")
}

fn overview_body(card: Card, input: &LobbyIn, view: &LobbyView) -> Element {
    let words = input.words;
    let label = |msg: Msg| say(words, msg);
    let button = |msg, press| action(card, &label(msg)).on_press(press);
    let mut body = card.body();
    if view.seats.len() > 1 || view.invite.is_some() {
        let mut seats =
            amethyst::section(icons::CHAIN, &label(Msg::screen_lobby_match())).gap(space::S);
        if let Some(invite) = &view.invite {
            let code = line(&label(Msg::screen_lobby_invite_code(invite.as_str()))).ellipsis();
            let copy = button(Msg::screen_lobby_copy(), Message::CopyInvite);
            let invitation = if card.stacked() {
                column().gap(space::S).child(code).child(copy)
            } else {
                row()
                    .align_items(Align::Center)
                    .gap(space::M)
                    .child(code.grow(1.0).basis(0.0))
                    .child(copy.min_width(size::AMETHYST_TARGET).padding(space::S))
            };
            seats = seats.child(invitation);
        }
        for msg in summary::seats(view, words) {
            seats = seats.child(line(&label(msg)));
        }
        if view.seats.get(1).is_some_and(|seat| seat.name.is_none()) {
            seats = seats.child(line(&label(Msg::screen_lobby_waiting_for_guest())));
        } else {
            seats = seats.child(line(&label(summary::score(view))).color(color::AMETHYST_HEADING));
        }
        if let Some(result) = summary::result(view, words) {
            seats = seats.child(line(&label(result)));
        }
        if view.ai && hosting(view) {
            seats = seats.child(button(
                Msg::screen_lobby_choose_opponent(),
                Message::ChooseOpponent,
            ));
        }
        body = body.child(seats);
    }
    let loaded = own(view).filter(|seat| seat.loaded);
    let name = match (&input.lobby.deck_name, loaded) {
        (_, None) => label(Msg::screen_lobby_no_deck()),
        (Some(name), _) => name.clone(),
        _ => label(Msg::screen_lobby_deck_loaded()),
    };
    let mut deck = amethyst::section(icons::BOOK, &label(Msg::screen_lobby_deck()))
        .gap(space::S)
        .child(line(&name));
    if let Some(seat) = loaded {
        deck = deck.child(line(&label(counts(seat.main_count, seat.side_count))));
    }
    deck = deck.child(pair(
        card,
        button(Msg::screen_lobby_change(), Message::Change),
        button(Msg::screen_lobby_sideboard(), Message::Sideboard).enabled(loaded.is_some()),
    ));
    if loaded.is_some() {
        deck = deck.child(button(Msg::screen_lobby_unload(), Message::Unload));
    }
    if !view.unknown.is_empty() {
        deck = deck
            .child(line(&label(Msg::screen_lobby_unknown_cards())).color(color::AMETHYST_HEADING));
        for name in &view.unknown {
            deck = deck.child(line(name));
        }
    }
    body.child(deck).child(pair(
        card,
        button(Msg::screen_lobby_assists(), Message::Assists),
        button(Msg::screen_lobby_game(), Message::Game),
    ))
}

fn game(card: Card, input: &LobbyIn, view: &LobbyView) -> (Element, Option<Element>) {
    let current = view.settings;
    let label = |msg: Msg| say(input.words, msg);
    let mut body = card.body();
    let mut save = None;
    let life_label = label(Msg::screen_lobby_starting_life());
    let hand_label = label(Msg::screen_lobby_starting_hand_size());
    if hosting(view) {
        let mut life = input.fields.get(STARTING_LIFE);
        let mut hand = input.fields.get(STARTING_HAND_SIZE);
        life.placeholder = current.starting_life.to_string();
        hand.placeholder = current.starting_hand_size.to_string();
        let change = asked_settings(current, &life.text, &hand.text)
            .ok()
            .flatten();
        let number = |id, state: &_, invalid| {
            let control = amethyst::text_field(id, state);
            if invalid {
                control
                    .color(color::EMBER)
                    .border((color::EMBER, size::FIELD_BORDER))
            } else {
                control
            }
        };
        body = body
            .child(card.row(
                &life_label,
                number(STARTING_LIFE, &life, unreadable::<i32>(&life.text)),
            ))
            .child(card.row(
                &hand_label,
                number(STARTING_HAND_SIZE, &hand, unreadable::<u16>(&hand.text)),
            ));
        save = Some(
            card.action(&label(Msg::screen_lobby_save_settings()))
                .enabled(change.is_some())
                .on_press(Message::SaveSettings(change)),
        );
    } else {
        body = body
            .child(card.row(&life_label, line(&current.starting_life.to_string())))
            .child(card.row(&hand_label, line(&current.starting_hand_size.to_string())));
    }
    body = body.child(card.row(
        &label(Msg::screen_lobby_first()),
        line(&settings::first_name(view, input.words)),
    ));
    (body, save)
}
