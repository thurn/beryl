//! Browse recordings separately from the replay controls. The playground
//! keeps its search and examples while the game and its dock cover the menu.

use super::{Inputs, Message, State};
use crate::screens::tools::{Tool, entry, note};
use kit_base::tokens::{color, space};
use kit_ui::element::{Action, Element};
use kit_ui::widgets::amethyst::{self, Card};
use vellum_messages::Msg;
use vellum_protocol::protocol::Side;

pub(super) fn view(state: &State, input: &Inputs, tool: Tool) -> Element {
    let words = &input.words;
    let card = Card::fit(input.window, input.column.is_some());
    let body = card.body().gap(space::M);
    let body = match tool {
        Tool::Scenarios => {
            let mut field = input.filter.clone();
            field.placeholder = words.format(&Msg::screen_find_a_card());
            let query = words.lower(&state.filter);
            let mut rows = state
                .recordings
                .iter()
                .filter(|name| words.lower(name).contains(&query))
                .map(|name| {
                    entry(
                        name,
                        state.selected.as_ref() == Some(name),
                        Action::new(Message::Select(name.clone())),
                    )
                })
                .peekable();
            let empty = rows.peek().is_none();
            body.child(amethyst::text_field(super::FILTER, &field))
                .child(Tool::Playground.link(card, words))
                .children((!state.stories.is_empty()).then(|| Tool::Stories.link(card, words)))
                .children(
                    empty.then(|| note(&words.format(&Msg::hud_remaining_no_matching_names()))),
                )
                .children(rows)
        }
        Tool::Recording => recording(state, input, card, body),
        Tool::Playground => {
            let mut field = input.card.clone();
            field.placeholder = words.format(&Msg::screen_play_a_card());
            body.child(amethyst::text_field(super::CARD, &field))
                .children(
                    state
                        .found
                        .as_ref()
                        .map(|name| entry(name, false, Action::new(Message::Pick))),
                )
                .children(
                    (state.no_match && !state.card.is_empty())
                        .then(|| note(&words.format(&Msg::hud_remaining_no_matching_names()))),
                )
        }
        Tool::Examples => examples(state, input, body),
        Tool::Stories | Tool::Preview => return super::view::testing(state, input),
    };
    tool.show(card, words, body, None)
}

fn recording(state: &State, input: &Inputs, card: Card, body: Element) -> Element {
    let words = &input.words;
    let Some(name) = state
        .selected
        .as_ref()
        .filter(|name| state.recordings.contains(name))
    else {
        return body.child(note(&words.format(&Msg::hud_remaining_no_matching_names())));
    };
    let seats = [
        (Side::YOU, Msg::hud_notices_you()),
        (Side::OPPONENT, Msg::screen_them()),
    ];
    body.child(note(name).color(color::AMETHYST_HEADING))
        .children(seats.map(|(seat, label)| {
            amethyst::checkbox(&words.format(&label), state.seat == seat)
                .on_press(Message::Seat(seat))
        }))
        .child(
            card.action(&words.format(&Msg::screen_replay()))
                .on_press(Message::ReplaySelected(name.clone())),
        )
}

fn examples(state: &State, input: &Inputs, body: Element) -> Element {
    let words = &input.words;
    match &state.examples {
        Some(Ok(card)) => body
            .child(note(&card.name).color(color::AMETHYST_HEADING))
            .children(card.missing.iter().map(|message| note(message)))
            .children(
                card.examples
                    .is_empty()
                    .then(|| note(&words.format(&Msg::screen_no_examples()))),
            )
            .children((0u16..).zip(&card.examples).map(|(index, example)| {
                entry(
                    &example.text(words),
                    state.played == Some(index),
                    Action::new(Message::Play(index)),
                )
            })),
        Some(Err(why)) => body.child(note(why)),
        None => body.children(state.found.as_deref().map(note)),
    }
}
