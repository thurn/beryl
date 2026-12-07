//! Narrowing the phone's stacked prompt buttons where their words would not fit beside what
//! they stand next to.

use kit_base::geometry::Rect;
use kit_ui::element::{Element, holder};

use super::{Group, PromptSlots};

/// Like `middle_shifted` at the room's right end, but narrower than `width`: as wide as the
/// room right of every card whose box crosses it, if that room is at least a button's least
/// width and less than `width`.
pub(super) fn right_middle(slots: &PromptSlots, width: f32, height: f32, up: bool) -> Option<Rect> {
    let top = slots
        .middle_shifted(slots.middle_end() - width, width, height, up)?
        .y;
    let overlap = slots.metrics.overlap;
    let occupied = (slots.scene.into_iter())
        .flat_map(|scene| {
            [Group::YourRows, Group::TheirRows, Group::Stack]
                .into_iter()
                .flat_map(|group| scene.group(group))
        })
        .filter(|card| card.y < top + height - overlap && card.y + card.height > top + overlap)
        .map(|card| card.x + card.width)
        .fold(slots.middle_start(), f32::max);
    let room = slots.middle_end() - occupied - slots.metrics.gap;
    (slots.metrics.button_min_width..width)
        .contains(&room)
        .then(|| slots.middle_shifted(slots.middle_end() - room, room, height, up))
        .flatten()
}

/// Fits a button stack to the space left of the cards crossing the middle band.
pub(super) fn left_middle(slots: &PromptSlots, width: f32, height: f32, up: bool) -> Option<Rect> {
    let start = slots.middle_start();
    let top = slots.middle_shifted(start, width, height, up)?.y;
    let overlap = slots.metrics.overlap;
    let occupied = slots
        .scene
        .into_iter()
        .flat_map(|scene| {
            [Group::YourRows, Group::TheirRows, Group::Stack]
                .into_iter()
                .flat_map(|group| scene.group(group))
        })
        .filter(|card| card.y < top + height - overlap && card.y + card.height > top + overlap)
        .map(|card| card.x)
        .fold(slots.middle_end(), f32::min);
    let room = occupied - start - slots.metrics.gap;
    (slots.metrics.button_min_width..width)
        .contains(&room)
        .then(|| slots.middle_shifted(start, room, height, up))
        .flatten()
}

/// The box the stacked controls `more` take in place `slot` of the candidates that
/// `stacked_middles` lists after the strip, `placed`: narrowed where they would cover the life
/// orb (`clear_of_orb`), and with their words wrapped wherever they were narrowed, here or in
/// the last four places, which fit the room beside the cards.
pub(super) fn fit(
    slots: &PromptSlots,
    slot: usize,
    placed: Rect,
    more: &mut Element,
    buttons_only: bool,
) -> Rect {
    let narrowed = (slot == 0)
        .then(|| clear_of_orb(slots, placed, buttons_only))
        .flatten();
    if slot >= 7 || narrowed.is_some() {
        let placed = narrowed.unwrap_or(placed);
        wrap_buttons(more, placed.width, slots.metrics.button_text);
    } else if buttons_only {
        more.style.max_width = Some(placed.width);
    }
    let placed = narrowed.unwrap_or(placed);
    // The controls that a prompt places after these, such as a division's steppers, keep clear of them.
    if let Some(scene) = slots.scene {
        scene.register_prompt_stack(placed);
    }
    placed
}

/// The box for stacked buttons that no place could keep clear of the table, so that they stand
/// in the strip over the dock (slot 0, `placed`), narrowed to the room right of the viewer's
/// life orb where they would cross it. A long label, as in a locale whose words run longer than
/// English, would otherwise widen the buttons over the orb and cover the viewer's life total.
/// `None` where they clear the orb, where the room is narrower than a button's least width, or
/// where the stack holds controls other than buttons, which keep their size.
fn clear_of_orb(slots: &PromptSlots, placed: Rect, buttons_only: bool) -> Option<Rect> {
    let orb = slots.scene?.viewer_controls_bounds()?;
    let orb_right = orb.x + orb.width;
    let crosses = placed.y < orb.y + orb.height
        && orb.y < placed.y + placed.height
        && placed.x < orb_right
        && orb.x < placed.x + placed.width;
    let right = placed.x + placed.width;
    let width = right - orb_right - slots.metrics.gap;
    (buttons_only && crosses && width >= slots.metrics.button_min_width).then_some(Rect {
        x: right - width,
        width,
        ..placed
    })
}

/// Keeps labels readable in a narrowed stack `width` wide, with room for two lines: the words
/// wrap and shrink to two thirds of `text_size`.
fn wrap_buttons(more: &mut Element, width: f32, text_size: f32) {
    more.style.width = Some(width);
    for button in &mut more.children {
        button.style.fit = false;
        button.style.text.size = text_size * (2.0 / 3.0); // scene-literals: 3.0 gives two readable lines room in the button.
        *button = std::mem::replace(button, holder()).line_clamp(2);
    }
}

/// Narrows and wraps the dock's primary button when placed in slot 0 and overlapping a pile or
/// the viewer's controls, keeping the button clear of them.
pub(super) fn fit_dock(
    slots: &PromptSlots,
    slot: usize,
    placed: Rect,
    dock: &mut Element,
    pass_on_width: f32,
) -> Rect {
    if slot != 0 {
        return placed;
    }
    let Some(scene) = slots.scene else {
        return placed;
    };
    let overlap = slots.metrics.overlap;
    let right = placed.x + placed.width;
    let obstacle_right = scene
        .group(Group::Piles)
        .into_iter()
        .chain(scene.viewer_controls_bounds())
        .filter(|rect| {
            placed.y + overlap < rect.y + rect.height
                && rect.y + overlap < placed.y + placed.height
                && placed.x + overlap < rect.x + rect.width
                && rect.x + overlap < right
        })
        .map(|rect| rect.x + rect.width)
        .fold(f32::NEG_INFINITY, f32::max);
    if !obstacle_right.is_finite() {
        return placed;
    }
    let width = right - obstacle_right - slots.metrics.gap;
    let min_width = slots.metrics.button_min_width + pass_on_width;
    if !(width >= min_width && width < placed.width) {
        return placed;
    }
    if let Some(button) = dock.children.first_mut() {
        button.style.width = Some(width - pass_on_width);
        button.style.fit = false;
        button.style.text.size = slots.metrics.button_text * (2.0 / 3.0); // scene-literals: 3.0 gives two readable lines room in the button.
        *button = std::mem::replace(button, holder()).line_clamp(2);
    }
    Rect {
        x: right - width,
        width,
        ..placed
    }
}
