//! The main menu shows all settings in one scroll. The page reuses the
//! sheet's messages so both views save the same values and host requests.

mod preferences;

use super::super::{Dropdown, Info, Inputs, Message, State};
use super::{compact, graphics, input};
use crate::settings::{
    FontScale, FpsLimit, Graphics, ReduceMotion, RenderScale, Setting, WindowMode,
};
use kit_base::tokens::{color, size, type_style};
use kit_ui::element::{Action, Element, text};
use kit_ui::widgets::{
    MenuRow,
    amethyst::{self, Card},
    icons,
};
use vellum_messages::Msg;

pub(super) fn view(state: &State, input: &Inputs) -> Element {
    let card = Card::fit(input.window, compact(input));
    let page = Page { card, input, state };
    let title = |msg| input.words.format(&msg);
    let mut close =
        amethyst::icon(icons::CLOSE, &title(Msg::screen_close())).on_press(Message::Close);
    close.dismisses = true;
    let header = card
        .header(&title(Msg::screen_settings()), close)
        .min_height(size::AMETHYST_HEADER * card.height / size::AMETHYST_REFERENCE);
    let body = card.body().children([
        amethyst::section(icons::BOOK, &title(Msg::screen_tab_gameplay()))
            .children(page.gameplay()),
        amethyst::section(icons::WHOLE, &title(Msg::screen_tab_graphics()))
            .children(page.graphics()),
        amethyst::section(icons::GLINT, &title(Msg::screen_section_accessibility()))
            .children(page.accessibility()),
        amethyst::section(icons::SPEAKER, &title(Msg::screen_tab_audio())).children(page.audio()),
        amethyst::section(icons::LOCK, &title(Msg::screen_section_language_privacy()))
            .children(page.privacy()),
        amethyst::section(icons::MENU, &title(Msg::screen_tab_input()))
            .children(input::rows(state, input)),
    ]);
    card.assemble(header, body, None).name("settings")
}

struct Page<'a> {
    card: Card,
    input: &'a Inputs,
    state: &'a State,
}

impl Page<'_> {
    // In a short window with enlarged text a single word can be wider
    // than the space beside Help. Give controls the entire column there.
    fn stack_help(&self) -> bool {
        self.card.beside_info().width < size::SLIDER_WIDTH * self.input.settings.font_scale.factor()
    }

    fn help(&self, label: &str, control: Element, info: Option<Info>) -> Element {
        let Some(info) = info else {
            return if self.stack_help() {
                control
            } else {
                self.card.without_info(control)
            };
        };
        let open = self.state.info == Some(info);
        amethyst::with_help(
            control,
            amethyst::info(&format!("{label} info"), open).on_press(Message::Info(info)),
            open.then(|| info.explanation()),
            self.stack_help(),
        )
    }

    fn checkbox(
        &self,
        label: &Msg,
        checked: bool,
        setting: Setting,
        info: Option<Info>,
    ) -> Element {
        let label = self.input.words.format(label);
        let control = self
            .card
            .beside_info()
            .checkbox(&label, checked)
            .on_press(Message::Change(setting));
        self.help(&label, control, info)
    }

    fn field(
        &self,
        field: Dropdown,
        chosen: Setting,
        options: impl IntoIterator<Item = (Setting, String)>,
    ) -> Element {
        let (name, info) = match field {
            Dropdown::Language => (Msg::screen_language(), None),
            Dropdown::Quality => (Msg::screen_quality_level(), Some(Info::Quality)),
            Dropdown::FpsLimit => (Msg::screen_fps_limit(), None),
            Dropdown::Resolution => (Msg::screen_resolution(), Some(Info::Resolution)),
            Dropdown::FontScale => (Msg::screen_font_scale(), None),
            Dropdown::ReduceMotion => (Msg::screen_reduce_motion(), Some(Info::ReduceMotion)),
        };
        let label = self.input.words.format(&name);
        // A stacked field without a help button can use the whole row.
        // Its list then covers the section headings behind it on short screens.
        let full_width = compact(self.input) && info.is_none();
        let card = if full_width || self.stack_help() {
            self.card
        } else {
            self.card.beside_info()
        };
        let rows: Vec<_> = options
            .into_iter()
            .map(|(setting, value)| {
                let mut row = MenuRow::new(&value);
                row.checked = setting == chosen;
                row.enabled = setting != Setting::Graphics(Graphics::Enhanced)
                    || !self.state.enhanced_unavailable;
                row.action = row.enabled.then(|| Action::new(Message::Change(setting)));
                row
            })
            .collect();
        let selected = rows
            .iter()
            .find(|row| row.checked)
            .expect("the current value is a choice");
        // A stacked list can cover labels on either side of the help button.
        // Keep the trigger beside Help and let the popup span the column.
        let popup = if compact(self.input) { self.card } else { card };
        let trigger = popup.dropdown(
            &label,
            &selected.label,
            (self.state.dropdown == Some(field)).then_some(&rows),
            Action::new(Message::Dropdown(field)),
        );
        let row = card.row(&label, trigger);
        if full_width {
            row
        } else {
            self.help(&label, row, info)
        }
    }

    fn gameplay(&self) -> [Element; 4] {
        let s = self.input.settings;
        [
            self.checkbox(
                &Msg::screen_auto_tap(),
                s.auto_tap,
                Setting::AutoTap(!s.auto_tap),
                Some(Info::AutoTap),
            ),
            self.checkbox(
                &Msg::screen_auto_order_triggers(),
                s.auto_order,
                Setting::AutoOrder(!s.auto_order),
                Some(Info::AutoOrder),
            ),
            self.checkbox(
                &Msg::screen_auto_choose_replacements(),
                s.auto_replacement,
                Setting::AutoReplacement(!s.auto_replacement),
                Some(Info::AutoReplacement),
            ),
            self.checkbox(
                &Msg::screen_full_control(),
                s.full_control,
                Setting::FullControl(!s.full_control),
                None,
            ),
        ]
    }

    fn graphics(&self) -> Vec<Element> {
        let s = self.input.settings;
        let words = &self.input.words;
        let mut rows = vec![self.field(
            Dropdown::Quality,
            Setting::Graphics(s.graphics),
            Graphics::ALL.iter().map(|&value| {
                (
                    Setting::Graphics(value),
                    words.format(&graphics::quality_label(value)),
                )
            }),
        )];
        if self.state.enhanced_unavailable {
            rows.push(
                text(&words.format(&Msg::screen_enhanced_unavailable()))
                    .style(type_style::AMETHYST_HELP)
                    .color(color::AMETHYST_HEADING),
            );
        }
        if !compact(self.input) {
            rows.push(self.field(
                Dropdown::FpsLimit,
                Setting::FpsLimit(s.fps_limit),
                FpsLimit::ALL.iter().map(|&value| {
                    (
                        Setting::FpsLimit(value),
                        words.format(&graphics::limit_label(value)),
                    )
                }),
            ));
            let fullscreen = s.window_mode == WindowMode::Fullscreen;
            let next = if fullscreen {
                WindowMode::Windowed
            } else {
                WindowMode::Fullscreen
            };
            rows.push(self.checkbox(
                &Msg::screen_full_screen(),
                fullscreen,
                Setting::WindowMode(next),
                None,
            ));
            rows.push(if fullscreen {
                self.field(
                    Dropdown::Resolution,
                    Setting::RenderScale(s.render_scale),
                    RenderScale::ALL.iter().map(|&value| {
                        (
                            Setting::RenderScale(value),
                            graphics::percent(words, value.percent()),
                        )
                    }),
                )
            } else {
                self.field(
                    Dropdown::Resolution,
                    Setting::WindowSize(s.window_size),
                    graphics::window_sizes(self.input).into_iter().map(|value| {
                        (
                            Setting::WindowSize(value),
                            words.format(&graphics::size_label(value)),
                        )
                    }),
                )
            });
        }
        rows.push(self.checkbox(
            &Msg::screen_fps_monitor(),
            s.fps_monitor,
            Setting::FpsMonitor(!s.fps_monitor),
            None,
        ));
        rows
    }

    fn accessibility(&self) -> [Element; 3] {
        let s = self.input.settings;
        let words = &self.input.words;
        [
            self.field(
                Dropdown::FontScale,
                Setting::FontScale(s.font_scale),
                FontScale::ALL.iter().map(|&value| {
                    (
                        Setting::FontScale(value),
                        graphics::percent(words, value.percent()),
                    )
                }),
            ),
            self.field(
                Dropdown::ReduceMotion,
                Setting::ReduceMotion(s.reduce_motion),
                ReduceMotion::ALL.iter().map(|&value| {
                    (
                        Setting::ReduceMotion(value),
                        words.format(&graphics::motion_label(value)),
                    )
                }),
            ),
            self.checkbox(
                &Msg::screen_colourblind_indicators(),
                s.colourblind,
                Setting::Colourblind(!s.colourblind),
                Some(Info::Colourblind),
            ),
        ]
    }
}
