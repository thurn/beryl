//! Seats, score and the host's invite in the manual table lobby.

use super::{BODY, Fit, Message, counts, say};
use game_table::words::Words;
use kit_base::tokens::{color, space};
use kit_ui::element::{Align, Element, row, text};
use kit_ui::widgets::button;
use vellum_messages::Msg;
use vellum_protocol::ipc::LobbyView;

/// The match (`LobbySummary.tsx`), once a second seat exists: the invite code, each seat's name
/// and deck, whether the guest is ready, the score, and who won the last game.
pub(super) fn render(view: &LobbyView, fit: Fit, words: &Words) -> Option<Element> {
    if view.seats.len() < 2 {
        return None;
    }
    let mut match_section = fit.section(&say(words, Msg::screen_lobby_match()), words);
    if let Some(code) = &view.invite {
        match_section = match_section.child(
            row()
                .gap(space::M)
                .align_self(Align::Stretch)
                .align_items(Align::Center)
                .child(
                    text(&say(words, Msg::screen_lobby_invite_code(code.as_str())))
                        .style(BODY)
                        .color(color::TYPE)
                        .ellipsis()
                        .grow(1.0),
                )
                .child(button(&say(words, Msg::screen_lobby_copy())).on_press(Message::CopyInvite)),
        );
    }
    for line in seats(view, words) {
        match_section = match_section.child(text(&say(words, line)).style(BODY).color(color::TYPE));
    }
    if view.ai {
        match_section = match_section.child(
            fit.action(
                button(&say(words, Msg::screen_lobby_choose_opponent()))
                    .on_press(Message::ChooseOpponent),
            ),
        );
    }
    match_section = match_section.child(
        text(&say(words, score(view)))
            .style(BODY)
            .color(color::TYPE),
    );
    if let Some(result) = result(view, words) {
        match_section =
            match_section.child(text(&say(words, result)).style(BODY).color(color::TEXT_DIM));
    }
    if view.seats.get(1).is_some_and(|seat| seat.name.is_none()) {
        match_section = match_section.child(
            text(&say(words, Msg::screen_lobby_waiting_for_guest()))
                .style(BODY)
                .color(color::TEXT_DIM),
        );
    }
    Some(match_section)
}

/// A seat's name, or what a seat with none is called.
fn seat_name(name: Option<&str>, words: &Words) -> String {
    name.map_or_else(|| say(words, Msg::screen_lobby_guest()), str::to_owned)
}

pub(super) fn seats<'a>(view: &'a LobbyView, words: &'a Words) -> impl Iterator<Item = Msg> + 'a {
    view.seats.iter().map(move |seat| {
        let name = seat_name(seat.name.as_deref(), words);
        let deck = if seat.loaded {
            counts(seat.main_count, seat.side_count)
        } else {
            Msg::screen_lobby_no_deck()
        };
        if seat.seat.0 == 1 && seat.ready {
            Msg::screen_lobby_seat_ready(name, deck)
        } else {
            Msg::screen_lobby_seat(name, deck)
        }
    })
}

pub(super) fn score(view: &LobbyView) -> Msg {
    let score: Vec<String> = view
        .seats
        .iter()
        .map(|seat| seat.wins.to_string())
        .collect();
    Msg::screen_lobby_match_score(score.join("–"))
}

pub(super) fn result(view: &LobbyView, words: &Words) -> Option<Msg> {
    (view.game_number > 1).then(|| {
        let winner = (view.seats.iter()).find(|seat| Some(seat.seat) == view.last_winner);
        winner.map_or_else(Msg::screen_lobby_no_result, |seat| {
            let name = seat_name(seat.name.as_deref(), words);
            Msg::screen_lobby_won_game(name, (view.game_number - 1).to_string())
        })
    })
}
