//! The manual table directory and its two entry forms. The lobby owns
//! the saved list, connection errors and the choice of transport.

use game_manual::features::lobby::{EntryMessage, Message as LobbyMessage};
use game_manual::screens::table_entries::{EntryMode, INVITE, NAME};
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Element, text};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::icons;
use vellum_messages::Msg;

use super::super::keys::can_host;
use super::super::menu::{MenuAction, Page};
use super::{Inputs, Message};

fn reason(detail: &str) -> Element {
    text(detail)
        .style(type_style::AMETHYST_HELP)
        .color(color::AMETHYST_HEADING)
        .min_width(0.0)
        .shrink(0.0)
}

pub(super) fn tables(card: Card, input: &Inputs) -> Element {
    let say = |message: Msg| input.words.format(&message);
    let form_link = |mode| {
        let page = Page::TableForm(mode);
        card.action(&say(page.title()))
            .on_press(Message::Menu(MenuAction::Visit(page)))
    };
    let entries = input.entries;
    let manual = amethyst::section(icons::CHAIN, &say(Msg::table_entry_manual()))
        .gap(space::L)
        .children(can_host(input.column.is_some()).then(|| form_link(EntryMode::Host)))
        .child(form_link(EntryMode::Join))
        .child(
            card.action(&say(Msg::table_entry_solo_table()))
                .on_press(LobbyMessage::Entry(EntryMessage::Solo)),
        )
        .child(
            card.action(&say(Msg::table_entry_play_ai()))
                .on_press(LobbyMessage::Entry(EntryMessage::Ai)),
        );
    let mut body = card
        .body()
        .children(entries.error.as_deref().map(reason))
        .child(manual);
    if !entries.saved.is_empty() || entries.saved_error.is_some() {
        let mut saved =
            amethyst::section(icons::BOOK, &say(Msg::table_entry_saved())).gap(space::M);
        for table in &entries.saved {
            let names = match &table.guest {
                Some(guest) => say(Msg::table_entry_saved_names(
                    table.host.as_str(),
                    guest.as_str(),
                )),
                None => table.host.clone(),
            };
            let control = if let Some(error) = &table.unreadable {
                reason(&input.words.format(error))
            } else {
                card.action(&say(Msg::table_entry_resume()))
                    .height(size::AMETHYST_ROW)
                    .style(type_style::AMETHYST_LABEL)
                    .on_press(LobbyMessage::Entry(EntryMessage::Resume(table.id.clone())))
            };
            saved = saved.child(card.row(&names, control).name(&names));
        }
        if let Some(error) = &entries.saved_error {
            saved = saved.child(reason(error));
        }
        body = body.child(saved);
    }
    body
}

pub(super) fn form(card: Card, input: &Inputs, mode: EntryMode) -> Element {
    let say = |message: Msg| input.words.format(&message);
    let field = |label, id| card.row(&say(label), amethyst::text_field(id, &input.fields.get(id)));
    let name = input.fields.get(NAME).text.trim().to_owned();
    let invite = input.fields.get(INVITE).text.trim().to_owned();
    let (submit, option) = match mode {
        EntryMode::Host => (
            Msg::table_entry_host(),
            amethyst::checkbox(
                &say(Msg::table_entry_local_only()),
                input.entries.local_only,
            )
            .on_press(LobbyMessage::Entry(EntryMessage::LocalOnly)),
        ),
        EntryMode::Join => (
            Msg::table_entry_join(),
            field(Msg::table_entry_invite_code(), INVITE),
        ),
    };
    let ready = !name.is_empty() && (mode == EntryMode::Host || !invite.is_empty());
    card.body()
        .gap(space::L)
        .child(field(Msg::table_entry_name(), NAME))
        .child(option)
        .children(input.entries.error.as_deref().map(reason))
        .child(
            card.action(&say(submit))
                .enabled(ready)
                .on_press(LobbyMessage::Entry(EntryMessage::OpenTable {
                    name,
                    invite,
                })),
        )
        .child(
            card.action(&say(Msg::table_entry_cancel()))
                .on_press(Message::Menu(MenuAction::Back)),
        )
}
