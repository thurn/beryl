use crate::hud::HudIn;
use kit_base::tokens::{color, size, space, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{Align, Element, Justify, TextAlign, column, row, text};
use kit_ui::widgets::{button, icon_button, icons, primary};
use vellum_messages::Msg;
use vellum_protocol::prompt::{
    ButtonId, Click, CostSymbol, PromptButton, PromptView, Purpose, ShapeBody,
};

use super::Number;
use crate::prompts::bar::Controls;
pub(super) use crate::prompts::feature::bar_only as view;

/// These payments show their amount on the button between the two steps. Arena draws the value
/// of X the same way, as "Pay" over "X = 2" on the button between −5, −, + and +5, and shows
/// neither the value nor the cost it makes anywhere else (`0VsYGs88NXA 55:32.5`,
/// `3sEoP_s4DQE 25:01.5`).
pub(in crate::prompts) fn inline_confirm(prompt: &PromptView) -> Option<&PromptButton> {
    if !matches!(
        prompt.purpose,
        Purpose::X | Purpose::Replicate | Purpose::Multikicker | Purpose::PayAnyCounters
    ) || !matches!(prompt.body, ShapeBody::Number { .. })
    {
        return None;
    }
    prompt
        .buttons
        .iter()
        .find(|button| button.id == ButtonId::Confirm)
}

/// A number's value, with what it means, between the step to the value below it and the step
/// to the value above it, as the web's `Stepper` draws it, and about how large it is drawn. A
/// step with no value to go to cannot be pressed. A number drawn as a cost's symbols is
/// drawn as [`cost_row`]. Nothing for any other prompt.
pub(in crate::prompts) fn stepper(prompt: &PromptView, input: &HudIn) -> Option<Controls> {
    let ShapeBody::Number {
        values,
        range_max,
        value,
        detail,
        symbols,
    } = &prompt.body
    else {
        return None;
    };
    if !symbols.is_empty() {
        return Some(cost_row(symbols));
    }
    let words = &input.words;
    let detail = detail.as_ref().map(|detail| words.format(detail));
    let at = values.iter().position(|n| n == value);
    let below = at.and_then(|at| at.checked_sub(1)).map(|at| values[at]);
    let above = at.and_then(|at| values.get(at + 1).copied());
    // A range runs from zero, or, for a count the client asks itself, from its one value.
    let least = values
        .first()
        .copied()
        .filter(|_| range_max.is_some())
        .unwrap_or(0);
    let (below, above) = range_max.map_or((below, above), |max| {
        (
            value.checked_sub(1).filter(|&next| next >= least),
            value.checked_add(1).filter(|&next| next <= max),
        )
    });
    let span = values
        .first()
        .zip(values.last())
        .map_or(0, |(first, last)| last.saturating_sub(*first));
    let large_steps = match prompt.purpose {
        Purpose::X | Purpose::Replicate | Purpose::Multikicker => true,
        Purpose::PayAnyCounters => range_max.is_some(),
        _ => span >= 10,
    };
    let offset = |n: Option<u64>| {
        n.filter(|n| range_max.map_or_else(|| values.contains(n), |max| (least..=max).contains(n)))
    };
    let step = |element: Element, to: Option<u64>| {
        let element = element.enabled(to.is_some());
        match to {
            Some(n) => element.on_press(Number::message(Click::Number { n, on: None })),
            None => element,
        }
    };
    let jump = |label, to| {
        let mut element = button(label)
            .width(size::ICON_BUTTON)
            .height(size::ICON_BUTTON);
        element.style.min_width = Some(size::ICON_BUTTON);
        element.style.padding = [0.0; 4];
        step(element, offset(to))
    };
    let (shown, size) = if let Some(confirm) = inline_confirm(prompt) {
        confirm_button(confirm, input, large_steps)
    } else {
        let value = value.to_string();
        let shown = column()
            .name("value")
            .align_items(Align::Center)
            .child(text(&value).style(type_style::TITLE))
            .children(
                detail
                    .as_deref()
                    .map(|detail| text(detail).style(type_style::BODY).color(color::TEXT_DIM)),
            );
        let size = input
            .profile
            .data()
            .hud
            .floating_prompt
            .map_or((0.0, 0.0), |metrics| {
                stepper_size(
                    &value,
                    detail.as_deref(),
                    metrics.character_width,
                    large_steps,
                )
            });
        (shown, size)
    };
    let element = row()
        .name("stepper")
        .gap(space::S)
        .align_items(Align::Center)
        .children(large_steps.then(|| jump("-5", value.checked_sub(5))))
        .child(step(
            icon_button(icons::MINUS, &words.format(&Msg::hud_control_less())),
            below,
        ))
        .child(shown)
        .child(step(
            icon_button(icons::PLUS, &words.format(&Msg::hud_control_more())),
            above,
        ))
        .children(large_steps.then(|| jump("+5", value.checked_add(5))));
    Some(Controls { element, size })
}

/// Fit the amount beside the step buttons without shrinking their press targets.
fn confirm_button(
    confirm: &PromptButton,
    input: &HudIn,
    large_steps: bool,
) -> (Element, (f32, f32)) {
    let label = input.words.format(&confirm.label);
    let caption = input.words.format(&confirm.caption);
    if !caption.is_empty() {
        return two_line_confirm(confirm, (&label, &caption), input, large_steps);
    }
    let mut control = primary(&label)
        .height(size::ICON_BUTTON)
        .min_width(size::ICON_BUTTON)
        .enabled(confirm.enabled)
        .on_press(crate::prompts::bar::Message::Button(confirm.id));
    let steps: u8 = if large_steps { 4 } else { 2 };
    let step_width = f32::from(steps) * (size::ICON_BUTTON + space::S);
    let width = input
        .profile
        .data()
        .hud
        .floating_prompt
        .map_or(size::BUTTON_WIDTH, |metrics| {
            let window = input.window;
            let available = window.size.width
                - window.safe_area.left
                - window.safe_area.right
                - 2.0 * metrics.gap
                - step_width;
            let text = metrics.text_width(&label, metrics.button_text * input.font_scale);
            let width = (text + 2.0 * metrics.button_padding)
                .clamp(size::ICON_BUTTON, available.max(size::ICON_BUTTON));
            control.style.width = Some(width);
            control.style.text.size = metrics.button_text;
            control.style.padding = [0.0, metrics.button_padding, 0.0, metrics.button_padding];
            width
        });
    (control, (width + step_width, size::ICON_BUTTON))
}

/// The button that confirms a value whose caption says what it is, as Arena's X prompt draws
/// it: its label over its caption, both inside the button, which is no taller than the steps
/// beside it ("Pay" over "X = 2", `0VsYGs88NXA 55:32.5`).
fn two_line_confirm(
    confirm: &PromptButton,
    (label, caption): (&str, &str),
    input: &HudIn,
    large_steps: bool,
) -> (Element, (f32, f32)) {
    let line = |words: &str| {
        text(words)
            .style(type_style::STEPPER_PAY)
            .color(color::PRIMARY_INK)
            .text_align(TextAlign::Center)
    };
    let steps: u8 = if large_steps { 4 } else { 2 };
    let step_width = f32::from(steps) * (size::ICON_BUTTON + space::S);
    // On the phone the row fits between the window's safe edges, as `confirm_button`'s does.
    let width =
        input
            .profile
            .data()
            .hud
            .floating_prompt
            .map_or(size::STEPPER_PAY_WIDTH, |metrics| {
                let window = input.window;
                let available = window.size.width
                    - window.safe_area.left
                    - window.safe_area.right
                    - 2.0 * metrics.gap
                    - step_width;
                // The phone's table leaves little room beside the life orb and the heading, so
                // the button is as wide as its longer line needs, not Arena's 160 pixels.
                let text =
                    metrics.text_width(label, type_style::STEPPER_PAY.size * input.font_scale);
                let caption =
                    metrics.text_width(caption, type_style::STEPPER_PAY.size * input.font_scale);
                let wanted = text.max(caption) + 2.0 * metrics.button_padding;
                wanted
                    .clamp(size::ICON_BUTTON, size::STEPPER_PAY_WIDTH)
                    .min(available.max(size::ICON_BUTTON))
            });
    let mut control = primary(label)
        .width(width)
        .height(size::ICON_BUTTON)
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .enabled(confirm.enabled)
        .on_press(crate::prompts::bar::Message::Button(confirm.id));
    control.text = None;
    // `narrow::place_number` narrows the button to fit beside the piles on a small phone.
    control.style.min_width = Some(size::ICON_BUTTON);
    control.style.padding = [0.0; 4];
    let control = control.child(
        column()
            .name("pay")
            .align_items(Align::Center)
            .child(line(label))
            .child(line(caption)),
    );
    (control, (width + step_width, size::ICON_BUTTON))
}

/// About how large a number's stepper is drawn with `value` over `detail`, from the count of
/// their characters: an estimate on the generous side, as `bar::button_width` makes, which only
/// decides where the stepper stands on the phone. `detail` is a cost, each `{...}` of which is
/// one mana symbol drawn about as wide as its type is tall, and each other character of which
/// counts as wide as its type is tall too.
fn stepper_size(
    value: &str,
    detail: Option<&str>,
    character_width: f32,
    large_steps: bool,
) -> (f32, f32) {
    let line = |style: TypeStyle| style.size * style.line_height;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a value and its cost are a few characters"
    )]
    let (value_width, detail_width) = (
        value.chars().count() as f32 * type_style::TITLE.size * character_width,
        detail.map_or(0.0, |detail| {
            let symbols = detail.split('{').skip(1).count();
            let inside: usize = (detail.split('{').skip(1))
                .map(|part| part.split('}').next().map_or(0, str::len) + 2)
                .sum();
            (detail.chars().count() - inside + symbols) as f32 * type_style::BODY.size
        }),
    );
    let shown = (
        value_width.max(detail_width),
        line(type_style::TITLE) + detail.map_or(0.0, |_| line(type_style::BODY)),
    );
    let steps: u8 = if large_steps { 4 } else { 2 };
    (
        f32::from(steps) * (size::ICON_BUTTON + space::S) + shown.0,
        size::ICON_BUTTON.max(shown.1),
    )
}

/// A cost symbol by symbol, as Arena's "Select Cost" draws it (`g_Oit-lEcs4 10:46`): a symbol
/// only mana pays is drawn as itself, and a Phyrexian symbol is a button that shows how it is
/// paid now, its color's symbol for mana or the Phyrexian symbol for 2 life, and switches it
/// when pressed. A symbol that cannot switch cannot be pressed.
fn cost_row(symbols: &[CostSymbol]) -> Controls {
    let mut phyrexian = 0;
    let element = row()
        .name("cost")
        .gap(space::S)
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .children(symbols.iter().enumerate().map(|(i, symbol)| {
            let Some(paid) = symbol.phyrexian else {
                return text(&symbol.symbol).style(type_style::TITLE);
            };
            phyrexian += 1;
            let shown = if paid.life {
                "{P}".to_owned()
            } else {
                symbol.symbol.replace("/P}", "}")
            };
            let mut element = button(&shown)
                .name(&format!("Phyrexian symbol {phyrexian}"))
                .min_width(size::ICON_BUTTON)
                .min_height(size::ICON_BUTTON)
                .selected(paid.life)
                .enabled(paid.enabled);
            element.style.text = type_style::TITLE;
            element.style.width = None;
            element.style.height = None;
            element.style.padding = [0.0; 4];
            match u16::try_from(i) {
                Ok(index) if paid.enabled => {
                    element.on_press(Number::message(Click::Entry { index }))
                }
                _ => element,
            }
        }));
    #[expect(clippy::cast_precision_loss, reason = "a cost has a few symbols")]
    let width = symbols.len() as f32 * (size::ICON_BUTTON + space::S);
    Controls {
        element,
        size: (width, size::ICON_BUTTON),
    }
}
