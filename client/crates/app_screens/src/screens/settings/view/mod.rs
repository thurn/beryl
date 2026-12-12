//! The settings sheet, shown over any screen. A row of tabs (Gameplay, Graphics, Audio and
//! Input) sits under the title, the open tab's settings scroll under the tabs, and
//! the foot stays in view on every tab: Choose for me, while the viewer has a decision open, and
//! Concede in a game, Log and Report bug in a compact window
//! on the game screen, the credits and the build's commit. It began as the web interface's gear
//! panel (`Settings` in `ui/src/game/Corner.tsx`, `SoundPanel` and `Credits` in
//! `ui/src/audio/SoundControls.tsx`, `ui/src/screens/styles/settings.css`).

mod audio;
mod gameplay;
mod graphics;
mod input;
mod menu;

pub use input::describe_binding;

use super::{Info, Inputs, Message, State, Tab};
use crate::settings::Setting;
use game_table::words::Words;
use kit_base::tokens::{color, ratio, size, space, type_style};
use kit_scene::SizeClass;
use kit_ui::element::{
    Action, Align, Element, Justify, LayerDepth, Overflow, Position, column, row, text,
};
use kit_ui::widgets::{button, icon_button, icons, primary, slider};
use vellum_messages::Msg;

include!(concat!(env!("OUT_DIR"), "/credits.rs"));

/// How far the gear stands from the window's top and right edges, in logical points.
pub const GEAR_INSET: f32 = size::SETTINGS_GEAR_INSET;

/// The label of a tab or of a setting's value is the size of a small button's
/// (`start_panel::small`), with half a button's padding, so that four tabs fit across the
/// sheet, and every value in a row is drawn at one size.
/// The button keeps its full height, which a phone's press target needs.
const TAB_TEXT: f32 = type_style::BUTTON.size * ratio::SMALL_SCALE;
const TAB_PADDING: f32 = size::BUTTON_PADDING / 2.0;

/// A button showing `label` at the size of the sheet's tabs and values, the primary one if
/// `chosen`, marked selected if so, and as wide as its share of the row.
fn small_button(label: &str, chosen: bool) -> Element {
    let mut element = if chosen {
        primary(label)
    } else {
        button(label)
    };
    element.style.text.size = TAB_TEXT;
    element.style.padding = [0.0, TAB_PADDING, 0.0, TAB_PADDING];
    element.min_width(0.0).grow(1.0).selected(chosen)
}

/// The column the client shows at the game screen's top right (UI Conventions, "Chrome"): the
/// gear that opens the sheet, the bug button under it when `bug`, and undo under that when
/// `undo` holds the press it sends, with no gap kept for a button left out. This is the web's `Corner` and `UndoButton`
/// (`ui/src/game/Corner.tsx`). The web hides its bug button while the report is open.
#[must_use]
pub fn corner(words: &Words, bug: bool, undo: Option<Action>) -> Element {
    // Clear, as `element::holder` is: a float's top element is otherwise drawn on a panel.
    column()
        .name("corner")
        .background([0; 4])
        .border(([0; 4], 0.0))
        .gap(size::CORNER_GAP)
        .child(
            icon_button(icons::GEAR, &words.format(&Msg::screen_settings()))
                .on_press(Message::Open),
        )
        .children(bug.then(|| {
            icon_button(icons::BUG, &words.format(&Msg::screen_report_bug()))
                .on_press(crate::screens::bug_report::Message::Open)
        }))
        .children(undo.map(|press| {
            let mut button = icon_button(icons::UNDO, &words.format(&Msg::screen_undo()));
            button.press = Some(press);
            button
        }))
}

/// Whether the window is compact, which leaves out the settings a phone's operating system
/// decides (the window, the frame rate and muting in the background).
fn compact(input: &Inputs) -> bool {
    input.layout.size_class == SizeClass::Compact
}

/// What the flat layer shows for the sheet: the panel in the middle of the window.
#[must_use]
pub(super) fn settings(state: &State, input: &Inputs) -> Element {
    if input.presentation == super::Presentation::Menu {
        return menu::view(state, input);
    }
    let size = input.window.size;
    let bounds = input.layout.slot.rect;
    let open = state.tab;
    let rows = match open {
        Tab::Gameplay => gameplay::rows(state, input),
        Tab::Graphics => graphics::rows(state, input),
        Tab::Audio => audio::rows(input),
        Tab::Input => input::rows(state, input),
    };
    // The rows take the height left between the tabs and the foot, and scroll within it.
    let rows = column()
        .name("settings rows")
        .gap(space::M)
        .grow(1.0)
        .shrink(1.0)
        .min_height(0.0)
        .align_self(Align::Stretch)
        .overflow(Overflow::Scroll)
        .children(rows);
    let notice = (open == Tab::Input)
        .then_some(input.input_tab.notice.as_deref())
        .flatten()
        .map(small);
    let panel = column()
        .name("settings panel")
        .width(bounds.width)
        .max_height(bounds.height)
        .padding(space::L)
        .gap(space::M)
        .background(color::PANEL)
        .radius(size::PANEL_RADIUS)
        .child(
            row()
                .align_items(Align::Center)
                .justify_content(Justify::SpaceBetween)
                .child(text(&input.words.format(&Msg::screen_settings())).style(type_style::TITLE))
                .child(
                    icon_button(icons::CLOSE, &input.words.format(&Msg::screen_close()))
                        .on_press(Message::Close),
                ),
        )
        .child(tabs(open, input, bounds.width - 2.0 * space::L))
        .children(notice)
        .child(rows)
        .child(foot(state, input));
    let mut sheet = column()
        .name("settings")
        .modal()
        .holds_focus()
        .position(Position::Absolute)
        .inset([Some(0.0); 4])
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .child(panel);
    // Paint and hit-test the modal sheet above raised or shown cards on the table, such as an
    // open card browser.
    sheet.layer_depth = LayerDepth::Foreground;
    sheet.style.padding = [
        bounds.y,
        (size.width - bounds.x - bounds.width).max(0.0),
        (size.height - bounds.y - bounds.height).max(0.0),
        bounds.x,
    ];
    sheet
}

/// The row of tabs, built as a row of choices is: one button for each tab the layout shows, the
/// open one shown as the primary button and marked selected. When the labels, at the player's
/// font scale, would not fit in `width`, the tabs stand in rows of two.
fn tabs(open: Tab, input: &Inputs, width: f32) -> Element {
    let shown = &Tab::ALL;
    let words = &input.words;
    let tab = |&tab: &Tab| {
        small_button(&words.format(&tab.label()), tab == open).on_press(Message::Tab(tab))
    };
    let scale = input.settings.font_scale.factor();
    let labels: f32 = shown
        .iter()
        .map(|tab| label_width(&words.format(&tab.label()), scale))
        .sum();
    let gaps = space::S * (shown.len() - 1) as f32;
    if labels + gaps <= width {
        return row()
            .name("settings tabs")
            .gap(space::S)
            .children(shown.iter().map(tab));
    }
    column().name("settings tabs").gap(space::S).children(
        shown
            .chunks(2)
            .map(|pair| row().gap(space::S).children(pair.iter().map(tab))),
    )
}

/// About how wide a tab showing `label` is drawn at `scale` times the tab's type.
#[expect(clippy::cast_precision_loss, reason = "a label is a few words")]
fn label_width(label: &str, scale: f32) -> f32 {
    let characters = label.chars().count() as f32;
    characters * TAB_TEXT * scale * ratio::LABEL_CHARACTER_WIDTH + 2.0 * TAB_PADDING
}

/// What stays under the rows on every tab: the game's actions, the credits and the commit.
fn foot(state: &State, input: &Inputs) -> Element {
    let layout = input.layout;
    let game = input.screen == crate::screens::Screen::Game;
    let mut actions = Vec::new();
    // In a compact window the menu opens the settings sheet, which also holds the log and
    // bug actions.
    let compact = layout.size_class == SizeClass::Compact;
    let action = |mut element: Element| {
        if compact {
            element.style.padding = [0.0, TAB_PADDING, 0.0, TAB_PADDING];
            element = element.min_width(layout.quick_action_min_width);
        }
        element
    };
    // The log and bug buttons share a row; the game's own actions stand in a column under it,
    // Choose for me above Concede.
    let mut quick = Vec::new();
    if compact && game {
        quick.push(
            action(button(&input.words.format(&Msg::screen_log()))).on_press(Message::ShowLog),
        );
        quick.push(
            action(button(&input.words.format(&Msg::screen_report_bug())))
                .on_press(Message::ReportBug),
        );
    }
    if game && !input.game_over {
        if input.can_delegate {
            actions.push(
                action(button(&input.words.format(&Msg::screen_choose_for_me())))
                    .on_press(Message::Delegate),
            );
        }
        // Asked once in place, as the web's `ConcedeButton`: the first press turns the button
        // into the confirmation, which closing the sheet puts back.
        let concede = if state.confirm_concede {
            primary(&input.words.format(&Msg::screen_concede_confirm()))
        } else {
            button(&input.words.format(&Msg::screen_concede()))
        };
        actions.push(action(concede).on_press(Message::Concede));
    }
    let gap = if compact { space::S } else { space::M };
    let actions = (!quick.is_empty() || !actions.is_empty()).then(|| {
        // On a short phone window the game's actions share a row, so that Concede stays in
        // the safe area; the confirmation's longer label takes the row to itself.
        let stacked = !compact || state.confirm_concede;
        let game_actions = if stacked {
            column().gap(space::S).children(actions)
        } else {
            row().gap(gap).children(actions)
        };
        column()
            .name("settings actions")
            .gap(space::S)
            .children((!quick.is_empty()).then(|| row().gap(gap).children(quick)))
            .children((!game_actions.children.is_empty()).then_some(game_actions))
    });
    column()
        .name("settings foot")
        .gap(space::S)
        .children(actions)
        .children(CREDITS.iter().map(|&(author, license, kinds, _)| {
            small(
                &input
                    .words
                    .format(&Msg::screen_credit_line(kinds, author, license)),
            )
        }))
        .children(state.build.and_then(|commit| {
            // The bare first seven characters: Arena shows no label, and a build with no known
            // commit shows nothing.
            let short = commit.get(..7)?;
            (commit != "unknown").then(|| small(short))
        }))
}

/// A line of small, dim type, such as the foot's credits or why a value cannot be chosen.
fn small(words: &str) -> Element {
    text(words)
        .style(type_style::MENU_HINT)
        .color(color::TEXT_DIM)
}

/// Adds a focusable explanation button and its open text to a setting.
fn explained(state: &State, info: Info, label: &str, setting: Element) -> Element {
    column()
        .gap(space::S)
        .child(
            row()
                .gap(space::S)
                .align_items(Align::Center)
                .child(setting.grow(1.0).shrink(1.0))
                .child(
                    // Without `shrink(0.0)` a long setting squeezes the button narrower
                    // than the 40-point touch target.
                    icon_button(icons::INFO, &format!("{label} info"))
                        .shrink(0.0)
                        .on_press(Message::Info(info)),
                ),
        )
        .children((state.info == Some(info)).then(|| small(info.explanation())))
}

/// A setting's row: its label, and its control at the row's end.
fn labelled(label: &str, control: Element) -> Element {
    row()
        .gap(space::M)
        .align_items(Align::Center)
        .justify_content(Justify::SpaceBetween)
        .child(text(label).shrink(1.0))
        .child(control)
}

/// An on and off switch named `label` that changes `change`'s setting. It keeps its position and
/// width steady when its text changes.
fn switch(words: &Words, label: &str, on: bool, change: fn(bool) -> Setting) -> Element {
    let mut control = if on {
        primary(&words.format(&Msg::screen_on()))
    } else {
        button(&words.format(&Msg::screen_off()))
    };
    control.role = kit_frame::frame::Role::Toggle;
    labelled(
        label,
        control
            .name(label)
            .min_width(size::FPS_MONITOR_TOGGLE)
            .radius(size::BUTTON_HEIGHT / 2.0)
            .selected(on)
            .on_press(Message::Change(change(!on))),
    )
}

/// A setting with a few values: its label over one button for each value, the chosen one shown
/// as the primary button and marked selected. Each button is named by the label and its value,
/// such as "Quality Level: Baseline", since values such as "100%" stand on more than one row.
fn choices(label: &str, options: impl IntoIterator<Item = Element>) -> Element {
    column()
        .name(label)
        .gap(space::S)
        .child(text(label))
        .child(row().gap(space::S).children(options))
}

/// The button for one value of the setting `label`, showing `value` and choosing `setting`.
fn choice(label: &str, value: &str, chosen: bool, setting: Setting) -> Element {
    small_button(value, chosen)
        .name(&format!("{label}: {value}"))
        .on_press(Message::Change(setting))
}

/// A slider for `setting` named `label`, with the label beside it.
fn level(label: &str, setting: Setting) -> Element {
    row()
        .gap(space::M)
        .align_items(Align::Center)
        .child(text(label))
        .child(slider(
            label,
            setting.level().unwrap_or(0),
            Message::Change(setting),
        ))
}

/// Who made the music and sounds, each author with their license and their packs.
fn credits(words: &Words) -> Element {
    column()
        .name("credits")
        .gap(space::S)
        .children(CREDITS.iter().map(|&(author, license, kinds, packs)| {
            column()
                .child(text(
                    &words.format(&Msg::screen_credit_heading(kinds, author, license)),
                ))
                .children(packs.iter().map(|pack| text(pack)))
        }))
}
