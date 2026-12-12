//! Saved decks, pasted lists and one-copy sideboard changes. The session owns
//! all counts. A move changes the list only when the next lobby view arrives.

use super::super::{DECKLIST_HEIGHT, LobbyIn, counts, say};
use super::{action, line};
use crate::features::lobby::Message;
use crate::manual::lobby::{DECK_NAME, DECKLIST, DeckPanel, own, swapped};
use game_table::words::Words;
use kit_base::tokens::{color, space, type_style};
use kit_ui::element::{Element, column};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::icons;
use vellum_messages::Msg;
use vellum_protocol::ipc::LobbyView;
use vellum_protocol::ipc::decks::SavedDeck;

type Contents = (Msg, Element, Option<Element>);

fn caption(words: &Words, saved: &SavedDeck) -> Element {
    line(&say(
        words,
        counts(u32::from(saved.main_count), u32::from(saved.side_count)),
    ))
}

pub(super) fn library(card: Card, input: &LobbyIn, panel: DeckPanel) -> Contents {
    if panel == DeckPanel::Paste {
        return paste(card, input);
    }
    let lobby = input.lobby;
    let words = input.words;
    let title = if panel == DeckPanel::Opponent {
        Msg::screen_lobby_choose_opponent_deck()
    } else {
        Msg::screen_lobby_choose_deck()
    };
    let mut body = card.body().gap(space::L);
    if let Some(error) = &lobby.deck_error {
        body = body.child(line(&words.format(error)).color(color::AMETHYST_HEADING));
    } else if lobby.saved.is_empty() {
        let state = if lobby.reading {
            Msg::screen_lobby_reading_decks()
        } else {
            Msg::screen_lobby_no_saved_decks()
        };
        body = body.child(line(&say(words, state)));
    }
    for (index, saved) in (0u16..).zip(&lobby.saved) {
        body = body.child(
            column()
                .gap(space::S)
                .shrink(0.0)
                .child(action(card, &saved.deck.name).on_press(Message::Review(index)))
                .child(caption(words, saved)),
        );
    }
    let paste = (panel == DeckPanel::Saved).then(|| {
        card.action(&say(words, Msg::screen_lobby_paste()))
            .on_press(Message::Paste)
    });
    (title, body, paste)
}

pub(super) fn review(card: Card, input: &LobbyIn, index: u16) -> Contents {
    let words = input.words;
    let Some(saved) = input.lobby.saved.get(usize::from(index)) else {
        return (Msg::screen_lobby_deck(), card.body(), None);
    };
    let deck = &saved.deck;
    let mut body = card
        .body()
        .child(line(&deck.name).style(type_style::AMETHYST_SECTION))
        .child(caption(words, saved));
    if !deck.unknown.is_empty() || !deck.skipped.is_empty() {
        body = body.child(
            line(&say(words, Msg::screen_lobby_unknown_cards())).color(color::AMETHYST_HEADING),
        );
        body = body.children(
            deck.unknown
                .iter()
                .chain(&deck.skipped)
                .map(|name| line(name)),
        );
    }
    for (title, cards) in [
        (Msg::screen_lobby_main_deck(), &deck.main),
        (Msg::screen_lobby_sideboard(), &deck.side),
    ] {
        if !cards.is_empty() {
            body = body.child(
                amethyst::section(icons::BOOK, &say(words, title))
                    .gap(space::S)
                    .children(cards.iter().map(|(name, count)| {
                        line(&say(
                            words,
                            Msg::screen_lobby_copies(count.to_string(), name.as_str()),
                        ))
                    })),
            );
        }
    }
    let load = card
        .action(&say(words, Msg::screen_lobby_load()))
        .on_press(Message::Pick(index));
    (Msg::screen_lobby_deck(), body, Some(load))
}

fn paste(card: Card, input: &LobbyIn) -> Contents {
    let words = input.words;
    let name = input.fields.get(DECK_NAME);
    let mut list = input.fields.get(DECKLIST);
    list.placeholder = say(words, Msg::screen_lobby_decklist_placeholder());
    let mut edit = amethyst::text_field(DECKLIST, &list).min_height(DECKLIST_HEIGHT);
    edit.multiline = true;
    let mut body = card
        .body()
        .child(card.row(
            &say(words, Msg::screen_lobby_deck_name()),
            amethyst::text_field(DECK_NAME, &name),
        ))
        .child(line(&say(words, Msg::screen_lobby_decklist())).style(type_style::AMETHYST_LABEL))
        .child(edit);
    if let Some(error) = &input.lobby.deck_error {
        body = body.child(line(&words.format(error)).color(color::AMETHYST_HEADING));
    }
    let import = card
        .action(&say(words, Msg::screen_lobby_import()))
        .enabled(
            !input.lobby.importing && !name.text.trim().is_empty() && !list.text.trim().is_empty(),
        )
        .on_press(Message::Import {
            name: name.text.trim().to_owned(),
            text: list.text,
        });
    (Msg::screen_lobby_paste(), body, Some(import))
}

pub(super) fn sideboard(card: Card, view: &LobbyView, words: &Words) -> Contents {
    let mut body = card.body();
    if let Some(seat) = own(view) {
        body = body.child(line(&say(words, counts(seat.main_count, seat.side_count))));
    }
    for (from_side, title, cards) in [
        (false, Msg::screen_lobby_main_deck(), &view.main),
        (true, Msg::screen_lobby_sideboard(), &view.side),
    ] {
        let mut section = amethyst::section(icons::BOOK, &say(words, title)).gap(space::S);
        for (index, (name, count)) in (0u16..).zip(cards) {
            let (short, full) = if from_side {
                (
                    Msg::screen_lobby_to_main(),
                    Msg::screen_lobby_move_to_main(name.as_str()),
                )
            } else {
                (
                    Msg::screen_lobby_to_sideboard(),
                    Msg::screen_lobby_move_to_sideboard(name.as_str()),
                )
            };
            let move_one = action(card, &say(words, short))
                .name(&say(words, full))
                .on_press(Message::ChangeLobby(
                    swapped(view, from_side, index).expect("the card is in the displayed zone"),
                ));
            let copies = say(
                words,
                Msg::screen_lobby_copies(count.to_string(), name.as_str()),
            );
            section = section.child(card.row(&copies, move_one));
        }
        body = body.child(section);
    }
    let done = card
        .action(&say(words, Msg::screen_lobby_done()))
        .on_press(Message::Back);
    (Msg::screen_lobby_sideboard_swap(), body, Some(done))
}
