//! The start feature's menu pages. These reuse the form's actions and fields
//! so that navigating between pages leaves edits in their owning feature.

use kit_base::tokens::space;
use kit_ui::element::{Element, column};
use kit_ui::widgets::amethyst::Card;
use kit_ui::widgets::{icon_button, icons};
use vellum_messages::Msg;

use super::super::menu::{MenuAction, Page};
use super::{Chosen, Inputs, LABEL, Message, Screen, SettingsMessage, State, bug_report};

pub(super) fn view(page: Page, state: &State, input: &Inputs) -> Element {
    let words = input.words;
    let card = Card::fit(input.window, input.column.is_some());
    let link = |page: Page| {
        card.action(&words.format(&page.title()))
            .on_press(Message::Menu(MenuAction::Visit(page)))
    };
    let title = words.format(&page.title());
    let body = column().gap(space::M).padding(space::M);
    let body = match page {
        Page::Home => {
            return card.home(
                &title,
                [
                    link(Page::SinglePlayer),
                    link(Page::Multiplayer),
                    card.action(&words.format(&Msg::screen_settings()))
                        .on_press(SettingsMessage::Open),
                    link(Page::About),
                ],
            );
        }
        Page::SinglePlayer => setup(body, state, input),
        Page::Multiplayer => body.children(game_manual::screens::table_entries::entries(
            input.entries,
            input.fields,
            input.column,
            words,
        )),
        Page::About => body.child(link(Page::DeveloperTools)),
        Page::DeveloperTools => body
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
            ),
    };
    let close = icon_button(icons::CLOSE, &words.format(&Msg::screen_close()))
        .enabled(!state.dealing())
        .on_press(Message::Menu(MenuAction::Back));
    card.assemble(card.header(&title, close), body, None)
}

fn setup(body: Element, state: &State, input: &Inputs) -> Element {
    let chosen = Chosen::of(state, input);
    let words = input.words;
    let touch = input.column.map(|layout| layout.target);
    let compact = input
        .column
        .map(|layout| (layout.target, layout.metrics.start.agent_name));
    let (start, back) = super::start_buttons(
        words,
        chosen.going_on,
        state,
        chosen.startable,
        input.session,
    );
    body.child(super::format_row(words, state, LABEL, touch))
        .child(super::deck_pickers(words, state, compact))
        .children(super::opponents_row(words, state, LABEL, touch))
        .child(super::effort_row(words, state.effort(), LABEL))
        .child(super::seed_row(words, &chosen.seed_state, chosen.seed_ok))
        .child(super::fair_box(words, state.fair))
        .children(back)
        .child(start)
}
