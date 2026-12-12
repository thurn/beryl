//! The start feature's menu pages. These reuse the form's actions and fields
//! so that navigating between pages leaves edits in their owning feature.

mod about;

use kit_base::tokens::{color, size, space};
use kit_frame::frame::Role;
use kit_ui::element::{Action, Element, Position, TipPlacement, TipSide, column, row};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::{hover_tip, icon_button, icons};
use vellum_messages::Msg;

use super::super::menu::{MenuAction, Page};
use super::{Chosen, Inputs, Message, Screen, SettingsMessage, State};

pub(super) fn view(page: Page, state: &State, input: &Inputs) -> Element {
    let words = input.words;
    let card = Card::fit(input.window, input.column.is_some());
    let link = |page: Page| {
        card.action(&words.format(&page.title()))
            .on_press(Message::Menu(MenuAction::Visit(page)))
    };
    let title = words.format(&page.title());
    if page == Page::SinglePlayer {
        if state.dealing() {
            return card.progress(&title, &words.format(&Msg::screen_dealing()));
        }
        if let Some(session) = state.confirming.filter(|id| Some(*id) == input.session) {
            return card.question(
                &words.format(&Msg::screen_new_game()),
                &words.format(&Msg::screen_concede_confirm()),
                card.action(&words.format(&Msg::screen_return_to_game()))
                    .on_press(Message::Open(Screen::Game)),
                card.action(&words.format(&Msg::screen_concede_and_start()))
                    .on_press(Message::Start(Some(session))),
            );
        }
    }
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
        Page::Multiplayer => super::multiplayer::tables(card, input),
        Page::TableForm(mode) => super::multiplayer::form(card, input, mode),
        Page::About => about::view(card, input, link(Page::DeveloperTools)),
        Page::DeveloperTools | Page::Tool(_) => about::tools(card, input),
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
        option(card, &words.format(&name), state.format == format).on_press(Message::Format(format))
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
    let advanced = state.advanced || !chosen.seed_ok;
    let disclosure = amethyst::disclosure(&words.format(&Msg::screen_advanced()), advanced)
        .enabled(chosen.seed_ok)
        .on_press(Message::Advanced);
    // Keep Start in the same scroll and focus order as the fields. Even a
    // keyboard-sized window can then reveal the active control in full.
    let body = card.body().gap(space::M);
    let width = card.width - 2.0 * (body.style.padding[1] + size::AMETHYST_HAIRLINE);
    body.child(formats)
        .child(super::deck_pickers(words, state, None, Some(card)))
        .children(
            state
                .commander_game()
                .then(|| opponents(card, state, input, width)),
        )
        .child(card.row(&label, slider))
        .child(disclosure)
        .children(advanced.then(|| details(card, state, input, &chosen)))
        .child(row().grow(1.0))
        .children(back.map(action))
        .child(action(start))
}

fn option(card: Card, name: &str, selected: bool) -> Element {
    let button = card
        .action(name)
        .padding(space::S)
        .selected(selected)
        .grow(1.0)
        .basis(0.0);
    if selected {
        button
            .background_image(Vec::new())
            .background(color::AMETHYST_SELECTION)
    } else {
        button
    }
}

fn opponents(card: Card, state: &State, input: &Inputs, width: f32) -> Element {
    use kit_base::tokens::type_style;
    use kit_ui::element::text;
    let label = input.words.format(&Msg::screen_opponents());
    let counts = |range: std::ops::RangeInclusive<u8>| {
        row().shrink(0.0).gap(space::S).children(range.map(|count| {
            option(card, &count.to_string(), state.opponents == count)
                .on_press(Message::Opponents(count))
        }))
    };
    let group = column().gap(space::S).shrink(0.0).child(
        text(&label)
            .style(type_style::AMETHYST_LABEL)
            .color(color::AMETHYST_TEXT),
    );
    let (first, last) = super::OPPONENTS.into_inner();
    let gaps = f32::from(last - first);
    if width >= (gaps + 1.0) * size::AMETHYST_TARGET + gaps * space::S {
        group.child(counts(super::OPPONENTS))
    } else {
        // Split the count across two lines on short landscape phones.
        let middle = first.midpoint(last);
        group
            .child(counts(first..=middle))
            .child(counts(middle + 1..=last))
    }
}

fn details(card: Card, state: &State, input: &Inputs, chosen: &Chosen) -> Element {
    use kit_base::tokens::type_style;
    use kit_ui::element::text;
    let words = input.words;
    let mut seed = amethyst::text_field(super::super::SEED, &chosen.seed_state);
    if !chosen.seed_ok {
        seed = seed
            .border((color::EMBER, size::BORDER))
            .color(color::EMBER);
    }
    column()
        .gap(space::S)
        .shrink(0.0)
        .child(card.row(&words.format(&Msg::screen_seed()), seed))
        .children((!chosen.seed_ok).then(|| {
            text(&words.format(&Msg::screen_invalid_seed()))
                .style(type_style::AMETHYST_HELP)
                .color(color::EMBER)
        }))
        .child(
            amethyst::checkbox(&words.format(&Msg::screen_fair_deal()), state.fair)
                .on_press(Message::FairDeal),
        )
}
