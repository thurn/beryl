//! Choosing a region hides the entire report card until the drag ends.
//! Choosing the whole window also works without a pointer.

use super::{BugStage, DESCRIPTION, Inputs, Message, State, whole_window};
use kit_base::tokens::{color, size, space, type_style};
use kit_ui::element::{Element, column, text};
use kit_ui::widgets::amethyst::{self, Card};
use kit_ui::widgets::icons;
use vellum_messages::Msg;

pub(super) fn view(state: &State, input: Inputs) -> Element {
    let card = Card::fit(input.window, input.layout.metrics.is_some());
    let label = |msg| input.words.format(&msg);
    let title = label(Msg::screen_report_bug());
    let close =
        amethyst::icon(icons::CLOSE, &label(Msg::screen_close_tool())).on_press(Message::Close);
    let header = card.header(&title, close);
    let mut body = card.body().gap(space::L);
    match &state.stage {
        BugStage::Options => {
            body = body
                .child(column().grow(1.0))
                .child(
                    card.action(&label(Msg::screen_whole_window()))
                        .on_press(Message::Whole(whole_window(input.window.size))),
                )
                .child(
                    card.action(&label(Msg::screen_drag_to_select()))
                        .on_press(Message::SelectRegion),
                )
                .child(column().grow(1.0));
        }
        BugStage::Describe { saving, error, .. } => {
            let mut draft = input.description;
            draft.placeholder = label(Msg::screen_what_went_wrong());
            let ready = !*saving && !draft.text.trim().is_empty();
            let note = |value: &str| {
                text(value)
                    .style(type_style::AMETHYST_HELP)
                    .color(color::AMETHYST_TEXT)
                    .shrink(0.0)
            };
            let submit = if *saving {
                Msg::screen_saving()
            } else {
                Msg::screen_submit()
            };
            body = body
                .child(
                    amethyst::text_field(DESCRIPTION, &draft)
                        .min_height(size::BUG_DESCRIPTION_HEIGHT),
                )
                .child(
                    amethyst::checkbox(&label(Msg::screen_ai_play()), state.ai)
                        .on_press(Message::Ai),
                )
                .child(note(&label(Msg::screen_bug_sends())))
                .children(
                    error
                        .as_ref()
                        .map(|error| note(error).color(color::AMETHYST_HEADING)),
                )
                .child(column().grow(1.0))
                .child(
                    card.action(&label(submit))
                        .enabled(ready)
                        .on_press(Message::Save),
                );
        }
        BugStage::Saved { .. } => {
            return card
                .progress(&title, &label(Msg::screen_saved()))
                .name("bug report")
                .modal()
                .holds_focus();
        }
        BugStage::Capturing { .. } | BugStage::Select { .. } => unreachable!(),
    }
    card.assemble(header, body, None)
        .name("bug report")
        .modal()
        .holds_focus()
}
