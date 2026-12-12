//! The start feature's menu pages. These reuse the form's actions and fields
//! so that navigating between pages leaves edits in their owning feature.

use kit_base::tokens::space;
use kit_ui::element::{Align, Element, Justify, Overflow, column, text};
use kit_ui::widgets::screen::whole_window;
use kit_ui::widgets::start_panel::{PANEL_WIDTH, panel_look};
use kit_ui::widgets::{button, icon_button, icons};
use vellum_messages::Msg;

use super::super::menu::{BODY, MenuAction, Page};
use super::{Chosen, Inputs, LABEL, Message, Screen, SettingsMessage, State, TITLE, bug_report};

fn link(input: &Inputs, page: Page) -> Element {
    button(&input.words.format(&page.title())).on_press(Message::Menu(MenuAction::Visit(page)))
}

pub(super) fn view(page: Page, state: &State, input: &Inputs) -> Element {
    let words = input.words;
    let mut body = column()
        .name(BODY)
        .gap(space::M)
        .overflow(Overflow::Scroll)
        .min_height(0.0)
        .shrink(1.0);
    body = match page {
        Page::Home => body
            .child(link(input, Page::SinglePlayer))
            .child(link(input, Page::Multiplayer))
            .child(button(&words.format(&Msg::screen_settings())).on_press(SettingsMessage::Open))
            .child(link(input, Page::About)),
        Page::SinglePlayer => setup(body, state, input),
        Page::Multiplayer => body.children(game_manual::screens::table_entries::entries(
            input.entries,
            input.fields,
            input.column,
            words,
        )),
        Page::About => body.child(link(input, Page::DeveloperTools)),
        Page::DeveloperTools => body
            .child(
                button(&words.format(&Msg::screen_gallery()))
                    .on_press(Message::Open(Screen::Gallery)),
            )
            .children(input.has_recordings.then(|| {
                button(&words.format(&Msg::screen_testing()))
                    .on_press(Message::Open(Screen::Testing))
            }))
            .child(
                button(&words.format(&Msg::screen_export_bug_reports()))
                    .on_press(bug_report::Message::Export),
            ),
    };
    let size = input.window.size;
    let safe = input.window.safe_area;
    let width = (size.width - safe.left - safe.right).min(PANEL_WIDTH);
    let mut panel = column()
        .name("menu")
        .gap(space::M)
        .padding(space::M)
        .width(width);
    if page != Page::Home {
        panel = panel.child(
            icon_button(icons::CLOSE, &words.format(&Msg::screen_close()))
                .align_self(Align::End)
                .enabled(!state.dealing())
                .on_press(Message::Menu(MenuAction::Back)),
        );
    }
    let panel = panel
        .child(
            text(&words.format(&page.title()))
                .style(TITLE)
                .align_self(Align::Center),
        )
        .child(body);
    let mut root = column()
        .name("start")
        .background([0; 4])
        .border(([0; 4], 0.0))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .child(panel_look(panel));
    root.style.padding = [safe.top, safe.right, safe.bottom, safe.left];
    whole_window(size, root)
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
