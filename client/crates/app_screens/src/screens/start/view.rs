//! The start screen, where a person sets the AI's effort and starts a game, as the web
//! interface's `StartScreen` (`ui/src/screens/StartScreen.tsx`, `start-panel.css`) laid it out:
//! one panel in the middle of the window with the decks, the effort slider, the seed, the
//! fair-deal box and the buttons, the manual tables' entries (`table_entries`) and the export of
//! bug reports, and the sound button in the corner.

use vellum_messages::Msg;
use vellum_protocol::DECKS;
use vellum_protocol::SessionId;

use super::super::bug_report;
use super::super::settings::Message as SettingsMessage;
use super::{Inputs, Message, ReportReceipt, Screen, State, effort_label, seed};
use game_table::words::Words;
use kit_base::tokens::{color, ratio, size, space, type_style};
use kit_frame::frame::Role;
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Align, Border, Display, Element, Justify, Position, Track, column, row, text,
};
use kit_ui::widgets::screen::{ScreenColumn, whole_window};
use kit_ui::widgets::start_panel::{
    PANEL_GAP, PANEL_PADDING, PANEL_WIDTH, checkbox, panel_look, small,
};
use kit_ui::widgets::{
    self, FieldState, button, field, icon_button, list, primary, slider, tooltip,
};

/// The seed field's width (`.start-seed input`).
const SEED_WIDTH: f32 = size::START_SEED_WIDTH;

/// How far the sound button stands from the window's right and bottom edges (`.sound-corner`).
const CORNER: f32 = size::START_CORNER;

/// A deck's radio dot's side.
const RADIO: f32 = size::START_RADIO;

/// `.start-title`: bold 38-point serif.
pub(super) const TITLE: TypeStyle = type_style::START_TITLE;

/// `.start-subtitle`: 19-point serif.
const SUBTITLE: TypeStyle = type_style::START_SUBTITLE;

/// `.start-agents legend`, `.start-seed` and `.start-fair`: semibold 15-point sans.
pub(super) const LABEL: TypeStyle = type_style::START_LABEL;

/// `.start-agent-name`: semibold 18-point serif.
const AGENT_NAME: TypeStyle = type_style::START_AGENT_NAME;

/// `.start-agent-about`: 14-point sans.
const ABOUT: TypeStyle = type_style::START_ABOUT;

/// What the start screen shows, including the testing shortcut when recordings are available.
#[must_use]
pub(super) fn start(state: &State, input: &Inputs) -> Element {
    if let Some(layout) = input.column {
        return start_column(state, input, layout);
    }
    let Chosen {
        going_on,
        seed_state,
        seed_ok,
        startable,
    } = Chosen::of(state, input);

    let short = input.window.size.height < size::START_COMPACT_HEIGHT;
    let (gap, padding, subtitle_pull) = if short {
        // On a 640-point desktop window the full gaps push the panel past the screen edges and
        // put the title under the top-edge failure notice.
        (
            space::S,
            [
                super::super::GEAR_INSET,
                size::START_PANEL_PADDING_SIDE,
                super::super::GEAR_INSET,
                size::START_PANEL_PADDING_SIDE,
            ],
            0.0,
        )
    } else {
        (PANEL_GAP, PANEL_PADDING, size::START_SUBTITLE_PULL)
    };

    let words = input.words;
    let heading = [
        text(&words.format(&Msg::screen_new_game()))
            .style(TITLE)
            .color(color::GOLD),
        text(state.deck().subtitle)
            .style(SUBTITLE)
            .color(color::TEXT_DIM)
            .margin([-subtitle_pull, 0.0, 0.0, 0.0]),
    ];
    // On a 640-point window two decks to a line take four lines for eight decks, which pushes
    // "New Game" under the top-edge failure notice. Five to a line fit ten decks in two lines
    // there; on taller windows at 150% scale three or more to a line wrap the deck names, so
    // those keep two.
    let columns = if short { 5 } else { DECK_COLUMNS };
    let decks = decks_list(words, state, None, columns);
    let seed_row = seed_row(words, &seed_state, seed_ok);
    let buttons = buttons(words, going_on, state, startable, input.session);
    let export_label = words.format(&Msg::screen_export_bug_reports());
    let export = small(button(&export_label)).on_press(bug_report::Message::Export);
    let export_tip = tooltip(
        &words.format(&Msg::screen_export_bug_reports_tip()),
        &export_label,
        input.tooltip,
    );

    let panel = column()
        .name("start panel")
        .width(PANEL_WIDTH)
        .align_items(Align::Center)
        .gap(gap);
    let panel = panel_look(panel)
        .children(heading)
        .child(decks)
        .child(effort_row(words, state.effort(), LABEL))
        .child(seed_row)
        .child(fair_box(words, state.fair))
        .child(buttons)
        .children(game_manual::screens::table_entries::entries(
            input.entries,
            input.fields,
            None,
            input.words,
        ))
        .child(export)
        .child(export_tip)
        .children(receipt_list(words, &state.receipts));
    let mut panel = panel;
    panel.style.padding = padding;

    // The layer draws a screen's top element as a panel unless its style says otherwise; this
    // one fills the window and only holds the panel and the corner, so it is clear.
    let screen = column()
        .name("start")
        .background([0; 4])
        .border(([0; 4], 0.0))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .child(panel)
        .child(corner(words));
    whole_window(input.window.size, screen)
}

/// What the screen's fields and choices allow, which both layouts read the same way.
struct Chosen {
    /// Whether an engine game goes on, which a new game concedes first.
    going_on: bool,
    /// The seed field, with its placeholder.
    seed_state: FieldState,
    /// Whether the seed field holds a seed or nothing.
    seed_ok: bool,
    /// Whether the start button can be pressed: the host has offered an opponent and the seed is
    /// good.
    startable: bool,
}

impl Chosen {
    fn of(state: &State, input: &Inputs) -> Self {
        let words = input.words;
        let going_on = input.in_progress;
        let mut seed_state = input.fields.get(super::SEED);
        words
            .format(&Msg::screen_random())
            .clone_into(&mut seed_state.placeholder);
        let seed_ok = seed(&seed_state.text).is_ok();
        let startable = state.agent.is_some() && seed_ok;
        Self {
            going_on,
            seed_state,
            seed_ok,
            startable,
        }
    }
}

/// The start screen on a phone, as the web's `.phone-start-screen` laid it out: one column
/// over the safe area with the decks and the sound button at its top and the effort slider
/// under them, then at its foot the seed, the fair-deal box, the start buttons one above the
/// other, the solo table and the export of bug reports. There is no title, as on the web's
/// phone. When the window is too short for all of it (the system keyboard is up), the whole
/// column scrolls, so every action stays in reach.
fn start_column(state: &State, input: &Inputs, layout: ScreenColumn) -> Element {
    let metrics = layout.metrics.start;
    let Chosen {
        going_on,
        seed_state,
        seed_ok,
        startable,
    } = Chosen::of(state, input);
    let words = input.words;
    let target = layout.target;
    let sound = icon_button(widgets::icons::SPEAKER, &words.format(&Msg::screen_sound()))
        .width(target)
        .height(target)
        .radius(target / 2.0)
        .on_press(SettingsMessage::Open);
    // The corner grows past `metrics.corner` when the decks take more than one line, and the
    // sound button stays at its top.
    let corner = row()
        .name("sound corner")
        .min_height(metrics.corner)
        .shrink(0.0)
        .align_items(Align::Start)
        .justify_content(Justify::End)
        .gap(metrics.agent_gap)
        .child(decks_list(words, state, Some(metrics), DECK_COLUMNS).grow(1.0))
        .child(sound);
    let label = TypeStyle {
        size: metrics.label,
        ..LABEL
    };
    let effort = effort_row(words, state.effort(), label)
        .min_height(metrics.field)
        .shrink(0.0);
    let mut seed_row = seed_row(words, &seed_state, seed_ok);
    seed_row.style.height = Some(metrics.field);
    seed_row.style.shrink = 0.0;
    if let Some(field) = seed_row.children.last_mut() {
        field.style.width = None;
        field.style.grow = 1.0;
        field.style.align_self = Some(Align::Stretch);
    }
    let fair = fair_box(words, state.fair)
        .min_height(metrics.field)
        .shrink(0.0);
    let (start, back) = start_buttons(words, going_on, state, startable, input.session);
    let export = button(&words.format(&Msg::screen_export_bug_reports()))
        .on_press(bug_report::Message::Export);
    let content = column()
        .name("start column")
        .gap(metrics.gap)
        .child(corner)
        .child(effort)
        // The rest stands at the foot of the column, as the web's `margin-top: auto` puts it.
        .child(row().name("space").grow(1.0))
        .child(seed_row)
        .child(fair)
        .child(layout.action(start))
        .children(back.map(|back| layout.action(back)))
        .children(game_manual::screens::table_entries::entries(
            input.entries,
            input.fields,
            Some(layout),
            input.words,
        ))
        .child(layout.action(export))
        .children(receipt_list(input.words, &state.receipts));
    // The start screen can cover a game in progress. Keep the background fixed behind the
    // scrolling controls so their labels remain legible over the table.
    layout
        .scrolling("start", input.window, content)
        .background(color::START_PANEL)
}

/// How many of the latest receipts the report list shows.
const RECEIPTS_SHOWN: usize = 3;

/// The report list under the export: one line for each of the latest bug reports the Worker
/// has answered finally, newest first, with the time it answered and, for an accepted report,
/// the id it gave. Empty until a report has been answered.
fn receipt_list(words: &Words, receipts: &[ReportReceipt]) -> Option<Element> {
    if receipts.is_empty() {
        return None;
    }
    let lines = receipts.iter().rev().take(RECEIPTS_SHOWN).map(|receipt| {
        let message = if receipt.accepted {
            Msg::screen_report_accepted(receipt.when.as_str(), receipt.worker_id.as_str())
        } else {
            Msg::screen_report_refused(receipt.when.as_str())
        };
        text(&words.format(&message))
            .style(ABOUT)
            .color(color::TEXT_DIM)
    });
    Some(
        column()
            .name("report receipts")
            .align_items(Align::Center)
            .children(lines),
    )
}

/// The AI's effort: its label, the slider at `level` and the engine steps a decision that
/// level gives the opponent's search, as `30M`, with the label in `style`.
fn effort_row(words: &Words, level: u8, style: TypeStyle) -> Element {
    let label = words.format(&Msg::screen_ai_effort());
    row()
        .name(&label)
        .align_self(Align::Stretch)
        .align_items(Align::Center)
        .gap(size::START_SEED_GAP)
        .child(text(&label).style(style).color(color::TEXT_DIM))
        .child(slider(&label, level, Message::Effort(level)))
        .child(text(&effort_label(level)).style(style).color(color::TYPE))
}

/// The seed's label and text field, holding `state`, drawn in ember unless `ok`.
fn seed_row(words: &Words, state: &FieldState, ok: bool) -> Element {
    let label = words.format(&Msg::screen_seed());
    let mut seed_field = field(super::SEED, state);
    seed_field.style.width = Some(SEED_WIDTH);
    seed_field.style.padding = [
        size::START_SEED_PADDING_Y,
        size::START_SEED_PADDING_X,
        size::START_SEED_PADDING_Y,
        size::START_SEED_PADDING_X,
    ];
    if !ok {
        seed_field.style.border = Some(Border::uniform(color::EMBER, size::BORDER));
        seed_field.style.color = Some(color::EMBER);
    }
    row()
        .name(&label)
        .align_items(Align::Center)
        .gap(size::START_SEED_GAP)
        .child(text(&label).style(LABEL).color(color::TEXT_DIM))
        .child(seed_field)
}

/// The start button, enabled if `startable`, and with a game `going_on`, the button back to it
/// before it (`.start-buttons`). The start button's words say what it will do: start, ask to
/// confirm a new game, or once `confirming`, concede and start.
fn buttons(
    words: &Words,
    going_on: bool,
    state: &State,
    startable: bool,
    session: Option<SessionId>,
) -> Element {
    let (start, back) = start_buttons(words, going_on, state, startable, session);
    // With a game in progress, going back to it comes first.
    row()
        .name("buttons")
        .gap(size::START_BUTTONS_GAP)
        .children(back)
        .child(start)
}

/// The start button and, with a game `going_on`, the button back to it. The start button's
/// words say what it will do: start, ask to confirm a new game, or once `confirming`, concede
/// and start. Going back to a game in progress is the primary button then. While a fair deal
/// is judged (`State::dealing`), the start button is disabled and says so, and nothing goes back.
fn start_buttons(
    words: &Words,
    going_on: bool,
    state: &State,
    startable: bool,
    session: Option<SessionId>,
) -> (Element, Option<Element>) {
    if state.dealing() {
        return (
            primary(&words.format(&Msg::screen_dealing())).enabled(false),
            None,
        );
    }
    let label = words.format(&if !going_on {
        Msg::screen_start()
    } else if state.confirming {
        Msg::screen_concede_and_start()
    } else {
        Msg::screen_new_game()
    });
    let start = if going_on {
        button(&label)
    } else {
        primary(&label)
    };
    let back = going_on.then(|| {
        primary(&words.format(&Msg::screen_return_to_game())).on_press(Message::Open(Screen::Game))
    });
    (
        start.enabled(startable).on_press(Message::Start(session)),
        back,
    )
}

/// The sound button in the window's corner (`SoundCorner`), which opens the settings.
fn corner(words: &Words) -> Element {
    let sound = icon_button(widgets::icons::SPEAKER, &words.format(&Msg::screen_sound()))
        .on_press(SettingsMessage::Open);
    row()
        .name("sound corner")
        .position(Position::Absolute)
        .inset([None, Some(CORNER), Some(CORNER), None])
        .child(sound)
}

/// The row that offers a deck or an agent, `(name, description)`, which a press answers with
/// `press`, as one of a group of radio buttons (`.start-agent`): a dot, the title, and the
/// description under it if there is one. The chosen row is tinted gold.
fn agent_row(
    (name, description): (&str, &str),
    press: Message,
    chosen: bool,
    compact: Option<kit_base::data::profiles::StartScreen>,
) -> Element {
    // The phone's rows are taller, with a larger dot and smaller type (`.phone-start-screen
    // .start-agent`), so each row is a touch target of its own.
    let radio = compact.map_or(RADIO, |metrics| metrics.radio);
    let (agent_name, about) = if let Some(metrics) = compact {
        (
            TypeStyle {
                size: metrics.agent_name,
                ..AGENT_NAME
            },
            TypeStyle {
                size: metrics.about,
                ..ABOUT
            },
        )
    } else {
        (AGENT_NAME, ABOUT)
    };
    let mut dot = row()
        .name("radio")
        .width(radio)
        .height(radio)
        .radius(radio / 2.0)
        .shrink(0.0)
        .border((color::GOLD, size::BORDER))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .margin([
            compact.map_or(size::START_RADIO_DROP, |_| 0.0),
            0.0,
            0.0,
            0.0,
        ]);
    if chosen {
        dot = dot.child(
            row()
                .name("dot")
                .width(radio / 2.0)
                .height(radio / 2.0)
                .radius(radio * ratio::QUARTER)
                .background(color::GOLD),
        );
    }
    let title = row()
        .name("title")
        .gap(space::M)
        .align_items(Align::End)
        .child(text(name).style(agent_name).color(color::TYPE));
    let words = column()
        .name("words")
        .grow(1.0)
        .shrink(1.0)
        .child(title)
        .children(
            (!description.is_empty())
                .then(|| text(description).style(about).color(color::TEXT_DIM)),
        );
    let mut element = Element::new(Role::Toggle)
        .name(name)
        .selected(chosen)
        .gap(size::START_AGENT_GAP)
        .radius(size::START_AGENT_RADIUS)
        .align_items(Align::Start)
        .on_press(press)
        .child(dot)
        .child(words);
    element.style.padding = if let Some(metrics) = compact {
        [
            metrics.agent_padding_y,
            metrics.agent_padding_x,
            metrics.agent_padding_y,
            metrics.agent_padding_x,
        ]
    } else {
        [
            size::START_AGENT_PADDING_Y,
            size::START_AGENT_PADDING_X,
            size::START_AGENT_PADDING_Y,
            size::START_AGENT_PADDING_X,
        ]
    };
    if let Some(metrics) = compact {
        element = element
            .min_height(metrics.agent_row)
            .align_items(Align::Center)
            .shrink(0.0);
    }
    if chosen {
        element = element
            .background(color::MENU_ACTIVE)
            .border((color::GOLD_SOFT, 1.0));
    }
    element
}

/// The "Fair deal" box (`.start-fair`): a checkbox and its label, which a press turns on or off.
fn fair_box(words: &Words, on: bool) -> Element {
    checkbox(&words.format(&Msg::screen_fair_deal()), on).on_press(Message::FairDeal)
}

/// How many decks the start screen puts side by side on one line, unless the window is short.
const DECK_COLUMNS: usize = 2;

/// The legend and rows that offer `DECKS`, as radio rows, `columns` to a line. A phone passes
/// its `compact` metrics.
fn decks_list(
    words: &Words,
    state: &State,
    compact: Option<kit_base::data::profiles::StartScreen>,
    columns: usize,
) -> Element {
    let rows = DECKS.iter().enumerate().map(|(at, deck)| {
        agent_row(
            (deck.title, ""),
            Message::Deck(at),
            state.deck == at,
            compact,
        )
    });
    // The decks stand two or more to a line: on a 640-point desktop window a column of six
    // pushed the panel past the window's top and bottom. A phone has no room for a legend, so its decks stand under no label of their
    // own, beside the sound button.
    let columns = vec![Track::Fraction(1.0); columns];
    let choices = if let Some(metrics) = compact {
        row()
            .name(&words.format(&Msg::screen_deck()))
            .display(Display::Grid)
            .grid_template_columns(columns)
            .gap(metrics.agent_gap)
            .children(rows.map(|row| row.shrink(1.0)))
    } else {
        list(&words.format(&Msg::screen_deck()), rows)
            .display(Display::Grid)
            .grid_template_columns(columns)
            .gap(space::S)
    };
    if compact.is_some() {
        return choices.shrink(0.0);
    }
    let style = TypeStyle {
        size: LABEL.size,
        ..LABEL
    };
    let legend = text(&words.format(&Msg::screen_deck_legend()))
        .style(style)
        .color(color::TEXT_DIM)
        .margin([0.0, 0.0, size::START_LEGEND_GAP, 0.0]);
    column()
        .name("decks")
        .align_self(Align::Stretch)
        .shrink(0.0)
        .child(legend)
        .child(choices)
}
