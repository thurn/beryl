//! Narrowing the phone's stacked prompt buttons where their words would not fit beside what
//! they stand next to.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::tokens::{size, space};
use kit_scene::hit::intersection;
use kit_ui::element::{Anchor, Element, holder};
use vellum_protocol::prompt::{ButtonId, PromptButton};

use super::{Controls, Group, PromptSlots, inset, rect, table_rows};
use crate::hud::placement_scene::PlacementScene;

/// A wide stepper can reach the life total from the row above Cancel on a short phone.
/// Use the dock for the stepper if Cancel fits above it beside the orb.
pub(super) fn number_in_dock(
    slots: &PromptSlots,
    cancel: &PromptButton,
    controls: &Controls,
) -> Option<(Rect, Element)> {
    if cancel.id != ButtonId::Cancel {
        return None;
    }
    let scene = slots.scene?;
    let orb = scene.viewer_controls_bounds()?;
    let (width, height) = controls.size;
    let amount = controls
        .element
        .children
        .iter()
        .find(|button| button.primary)?;
    let min_width = width - amount.style.width? + size::ICON_BUTTON;
    let gap = slots.metrics.gap;
    let bottom = slots.dock_bottom();
    let right = slots.dock.x + slots.dock.width;
    let dock_height = slots.dock.height;
    let over = (bottom - dock_height - gap).min(slots.strip_top());
    intersection(rect(right - width, over - height, width, height), orb)?;

    let piles = scene.group(Group::Piles);
    let stepper = right_of(
        rect(right - width, bottom - height, width, height),
        piles.iter().copied(),
        gap,
    );
    let cancel_width = slots.label_width(cancel);
    let above = right_of(
        rect(
            right - cancel_width,
            stepper.y - gap - dock_height,
            cancel_width,
            dock_height,
        ),
        piles.into_iter().chain([orb]),
        gap,
    );
    if stepper.width < min_width || above.width < slots.metrics.button_min_width {
        return None;
    }
    let blocked = [Group::YourRows, Group::TheirRows, Group::Stack]
        .into_iter()
        .flat_map(|group| scene.group(group))
        .chain([orb])
        .any(|obstacle| {
            intersection(stepper, obstacle).is_some() || intersection(above, obstacle).is_some()
        });
    if blocked {
        return None;
    }
    let mut cancel = fit_payment_label(slots, slots.button(cancel), above.width);
    cancel.anchor = Some(Anchor::Point(Vec2::new(right, above.y), Vec2::X));
    Some((stepper, cancel))
}

fn right_of(bounds: Rect, obstacles: impl IntoIterator<Item = Rect>, gap: f32) -> Rect {
    let x = obstacles
        .into_iter()
        .filter(|obstacle| intersection(bounds, *obstacle).is_some())
        .map(|obstacle| obstacle.x + obstacle.width + gap)
        .fold(bounds.x, f32::max);
    rect(x, bounds.y, bounds.x + bounds.width - x, bounds.height)
}

fn fit_payment_label(slots: &PromptSlots, mut button: Element, width: f32) -> Element {
    button.style.width = Some(width);
    button.style.padding = [0.0, space::S, 0.0, space::S];
    button.style.fit_least = slots.text_points;
    if button.text.as_deref().is_some_and(|label| {
        slots.metrics.text_width(label, slots.text_points) + 2.0 * space::S > width
    }) {
        button.style.fit = false;
        let two_lines = slots.dock.height / (2.0 * slots.font_scale);
        button.style.text.size = button.style.text.size.min(two_lines);
        button = button.line_clamp(2);
    }
    button
}

pub(super) fn place_number(
    slots: &PromptSlots,
    mut element: Element,
    bounds: Rect,
    original_width: f32,
) -> Element {
    narrow_amount(slots, &mut element, original_width - bounds.width);
    if let Some(scene) = slots.scene {
        scene.register_prompt_stack(bounds);
    }
    element.anchor = Some(Anchor::Point(
        Vec2::new(bounds.x + bounds.width, bounds.y + bounds.height),
        Vec2::ONE,
    ));
    element
}

/// Narrows the amount button of the payment stepper that `more` starts with by `by` pixels, so
/// that the row fits a room narrower than it was made for. Nothing where `by` is not positive or
/// `more` holds no stepper with an amount button.
pub(super) fn narrow_amount(slots: &PromptSlots, more: &mut Element, by: f32) {
    if by > 0.0
        && let Some(stepper) = more.children.first_mut()
        && let Some(amount) = stepper.children.iter_mut().find(|button| button.primary)
        && let Some(width) = amount.style.width
    {
        *amount = fit_payment_label(slots, std::mem::replace(amount, holder()), width - by);
    }
}

/// The least width of the payment stepper that `more` starts with, `width` wide as it was made:
/// its amount button as narrow as a step. `None` where `more` holds no such stepper.
pub(super) fn least_stepper_width(more: &Element, width: f32) -> Option<f32> {
    let amount = more
        .children
        .first()?
        .children
        .iter()
        .find(|button| button.primary)?;
    Some(width - amount.style.width? + size::ICON_BUTTON)
}

/// Use the space below the stack for a payment stepper when it fits above the dock.
pub(super) fn number_below_stack(
    slots: &PromptSlots,
    (width, height): (f32, f32),
    bottom: f32,
) -> Option<Rect> {
    let scene = slots.scene?;
    let stack = scene.group(Group::Stack);
    let front = stack
        .iter()
        .max_by(|a, b| (a.x + a.width).total_cmp(&(b.x + b.width)))?;
    let gap = slots.metrics.gap;
    let top = stack
        .iter()
        .map(|card| card.y + card.height)
        .fold(0.0, f32::max)
        + gap;
    let right = slots.bar.x + slots.bar.width;
    if top + height > bottom
        || top < slots.middle.y + slots.middle.height
        || width > slots.bar.width
    {
        return None;
    }
    let left = (front.x + (front.width - width) / 2.0).clamp(slots.bar.x, right - width);
    let mut avoids = table_rows();
    avoids.extend([Group::Piles.children(), PlacementScene::phase_query()]);
    scene
        .place(
            "stepper below stack",
            avoids,
            [inset(rect(left, top, width, height), 0.0)],
        )
        .map(|(_, bounds)| bounds)
}

/// Like `middle_shifted` at the room's right end, but narrower than `width`: as wide as the
/// room right of every card whose box crosses it, if that room is at least a button's least
/// width and less than `width`.
pub(super) fn right_middle(
    slots: &PromptSlots,
    (least, width, height): (f32, f32, f32),
    up: bool,
) -> Option<Rect> {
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
    (least..width)
        .contains(&room)
        .then(|| slots.middle_shifted(slots.middle_end() - room, room, height, up))
        .flatten()
}

/// Fits a button stack to the space left of the cards crossing the middle band.
pub(super) fn left_middle(
    slots: &PromptSlots,
    (least, width, height): (f32, f32, f32),
    up: bool,
) -> Option<Rect> {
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
    (least..width)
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
    (buttons_only, original_width): (bool, f32),
) -> Rect {
    let narrowed = (slot == 0)
        .then(|| clear_of_orb(slots, placed, buttons_only))
        .flatten();
    if slot >= 7 && !buttons_only {
        // A payment stepper narrows its amount button to the room beside the cards.
        narrow_amount(slots, more, original_width - placed.width);
    } else if slot >= 7 || narrowed.is_some() {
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
