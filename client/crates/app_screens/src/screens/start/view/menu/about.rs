//! Host version and bundled asset notices. The fixed header stays available
//! while a player scrolls past the audio credits to the other licenses.

use super::Inputs;
use crate::screens::{Screen, bug_report, settings, start::Message};
use kit_base::tokens::{color, space, type_style};
use kit_ui::element::{Align, Element, column, row, text};
use kit_ui::widgets::amethyst::Card;
use vellum_messages::Msg;

fn note(words: &str) -> Element {
    text(words)
        .style(type_style::AMETHYST_HELP)
        .color(color::AMETHYST_TEXT)
        .min_width(0.0)
        .shrink(0.0)
}

fn heading(words: &str) -> Element {
    text(words)
        .style(type_style::AMETHYST_SECTION)
        .color(color::AMETHYST_HEADING)
        .min_width(0.0)
        .shrink(0.0)
}

pub(super) fn view(card: Card, input: &Inputs, directory: Element) -> Element {
    let words = input.words;
    let release = row()
        .align_self(Align::Center)
        .gap(space::M)
        .shrink(0.0)
        .child(note(&words.format(&Msg::screen_vellum())))
        .children(
            input
                .build
                .version
                .map(|serial| note(&words.format(&Msg::screen_version(serial.to_string())))),
        );
    let build = column()
        .align_items(Align::Center)
        .gap(space::S)
        .shrink(0.0)
        .child(release)
        .children(input.build.commit.map(note));
    let credits = settings::CREDITS
        .iter()
        .map(|&(author, license, kinds, packs)| {
            column()
                .shrink(0.0)
                .gap(space::S)
                .child(
                    text(&words.format(&Msg::screen_credit_heading(kinds, author, license)))
                        .style(type_style::AMETHYST_LABEL)
                        .color(color::AMETHYST_HEADING),
                )
                .children(packs.iter().map(|pack| note(pack)))
        });
    let notices = [
        Msg::screen_about_source(env!("CARGO_PKG_LICENSE")),
        Msg::screen_about_fonts(),
        Msg::screen_about_symbols(),
        Msg::screen_about_icons(),
    ];
    card.body()
        .gap(space::L)
        .child(build)
        .child(directory)
        .child(heading(&words.format(&Msg::screen_about_credits())))
        .children(credits)
        .child(heading(&words.format(&Msg::screen_about_licenses())))
        .children(notices.iter().map(|notice| note(&words.format(notice))))
}

pub(super) fn tools(card: Card, input: &Inputs) -> Element {
    let words = input.words;
    card.body()
        .gap(space::M)
        .child(
            card.action(&words.format(&Msg::screen_gallery()))
                .on_press(Message::Open(Screen::Gallery)),
        )
        .children(input.has_recordings.then(|| {
            card.action(&words.format(&Msg::screen_testing()))
                .on_press(Message::Open(Screen::Testing))
        }))
        .child(
            card.action(&words.format(&Msg::screen_export_bug_reports()))
                .on_press(bug_report::Message::Export),
        )
        .child(note(&words.format(&Msg::screen_export_bug_reports_tip())))
}
