//! The start feature's menu pages. These reuse the form's actions and fields
//! so that navigating between pages leaves edits in their owning feature.

use kit_base::tokens::{color, size, space};
use kit_frame::frame::Role;
use kit_ui::element::{Action, Element, Position, TipPlacement, TipSide, column, row};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::{hover_tip, icon_button, icons};
use vellum_messages::Msg;

use super::super::menu::{MenuAction, Page};
use super::{Chosen, Inputs, Message, Screen, SettingsMessage, State, bug_report};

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
            let home = card.home(
                &title,
                [
                    link(Page::SinglePlayer),
                    link(Page::Multiplayer),
                    card.action(&words.format(&Msg::screen_settings()))
                        .on_press(SettingsMessage::Open),
                    link(Page::About),
                ],
            );
            return if input.column.is_some() || cfg!(any(target_os = "ios", target_os = "android"))
            {
                home
            } else {
                with_exit(home, input)
            };
        }
        Page::SinglePlayer => setup(card, state, input),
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

/// A sibling of the card stays outside the action column's focus group.
fn with_exit(home: Element, input: &Inputs) -> Element {
    let name = input.words.format(&Msg::screen_quit_game());
    let side = size::AMETHYST_EXIT;
    let safe = input.window.safe_area;
    let exit = amethyst::icon(icons::EXIT, &name)
        .width(side)
        .height(side)
        .radius(side / 2.0)
        .position(Position::Absolute)
        .inset([
            Some(safe.top + size::AMETHYST_EXIT_INSET),
            Some(safe.right + size::AMETHYST_EXIT_INSET),
            None,
            None,
        ])
        .on_press(Message::Menu(MenuAction::Quit));
    let tip = hover_tip(
        name.clone(),
        &name,
        input.tooltip,
        TipPlacement {
            target: Role::Button,
            side: TipSide::Below,
        },
    )
    .background(color::AMETHYST_PANEL)
    .border((color::AMETHYST_SILVER, size::AMETHYST_HAIRLINE))
    .color(color::AMETHYST_TEXT);
    home.child(exit).child(tip)
}

fn setup(card: Card, state: &State, input: &Inputs) -> Element {
    let chosen = Chosen::of(state, input);
    let words = input.words;
    let (start, back) = super::start_buttons(
        words,
        chosen.going_on,
        state,
        chosen.startable,
        input.session,
    );
    let action = |original: Element| {
        let mut button = card.action(&original.name).enabled(original.enabled);
        button.press = original.press;
        button
    };
    let choice = |format, name| {
        let selected = state.format == format;
        let button = card
            .action(&words.format(&name))
            .padding(space::S)
            .selected(selected)
            .grow(1.0)
            .basis(0.0)
            .on_press(Message::Format(format));
        if selected {
            button
                .background_image(Vec::new())
                .background(color::AMETHYST_SELECTION)
        } else {
            button
        }
    };
    let formats = row()
        .name(&words.format(&Msg::screen_format()))
        .gap(space::S)
        .shrink(0.0)
        .child(choice(
            super::FormatPick::Constructed,
            Msg::screen_constructed(),
        ))
        .child(choice(
            super::FormatPick::Commander,
            Msg::screen_commander(),
        ));
    let label = words.format(&Msg::screen_ai_effort());
    let level = state.effort();
    let slider = card.slider(
        &label,
        level,
        &super::effort_label(level),
        Action::new(Message::Effort(level)),
    );
    let mut seed = amethyst::text_field(super::super::SEED, &chosen.seed_state);
    if !chosen.seed_ok {
        seed = seed
            .border((color::EMBER, size::BORDER))
            .color(color::EMBER);
    }
    card.body()
        .child(formats)
        .child(super::deck_pickers(words, state, None, Some(card)))
        .children(super::opponents_row(
            words,
            state,
            super::LABEL,
            Some(size::AMETHYST_TARGET),
        ))
        .child(card.row(&label, slider))
        .child(card.row(&words.format(&Msg::screen_seed()), seed))
        .child(
            amethyst::checkbox(&words.format(&Msg::screen_fair_deal()), state.fair)
                .on_press(Message::FairDeal),
        )
        .children(back.map(action))
        .child(action(start))
}
