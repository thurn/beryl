//! The disabled "Opponent's Turn" button shown while the opponent acts with no prompt open.

use glam::Vec2;
use kit_ui::element::{Anchor, Element, holder};
use kit_ui::widgets::button;

use super::super::question::{bar_column, scale_short_dock};
use super::super::{dock_sized, opponent_acts};
use super::{PromptSlots, turn_action};
use crate::hud::HudIn;
use crate::hud::placement_scene::{Group, rect};

/// The words on the turn button's place while the opponent acts, Arena's label, which the
/// web's dock shows the same way (`waitingLabel` in `ui/src/stage/PromptBar.tsx`).
pub const OPPONENTS_TURN: &str = "Opponent's Turn";

/// What stands where the prompt's buttons do while no prompt is open and the opponent acts: a
/// disabled button saying "Opponent's Turn". The opponent acts while they decide, or while their
/// turn plays on without the viewer, as the web's `opponentActing` says. `None` at any other time.
#[must_use]
pub(in crate::prompts::bar) fn waiting(input: &HudIn) -> Option<Element> {
    let view = input.view?;
    if !opponent_acts(view) || input.prompt.is_some() {
        return None;
    }
    let label = button(OPPONENTS_TURN).enabled(false);
    let Some(slots) = PromptSlots::new(input, false) else {
        let dock = bar_column(input.profile).child(turn_action(dock_sized(label), None, ""));
        return Some(scale_short_dock(dock, input.profile));
    };
    // It stands where the dock would, raised over a hand whose back row stands in the strip. Where
    // that would cover a permanent of the viewer's back row and the label is too wide for the
    // middle band beside the phase icon or stack, it narrows to the room there and shrinks its
    // words to fit.
    let wide = slots.button_width(OPPONENTS_TURN);
    let line = slots.middle.y + slots.middle.height / 2.0;
    let half = slots.dock.height / 2.0;
    let occupied_right = slots
        .scene
        .into_iter()
        .flat_map(|scene| scene.group(Group::Stack))
        .filter(|item| item.y < line + half && item.y + item.height > line - half)
        .map(|item| item.x + item.width)
        .fold(slots.middle_start(), f32::max);
    // In the middle band, the label stays within the room beside the phase icon.
    let right = (slots.dock.x + slots.dock.width).min(slots.middle_end());
    let room = right - occupied_right - slots.metrics.gap;
    let narrow = (slots.metrics.button_min_width..wide)
        .contains(&room)
        .then_some(room);
    // The waiting label can extend past the middle band if the table is empty on its left.
    let left = slots.middle_start();
    let spare = (left + wide <= right).then(|| rect(left, line - half, wide, 2.0 * half));
    let (placed, slot) = slots.dock(OPPONENTS_TURN, wide, narrow, spare);
    let mut label = slots.sized(label);
    label.style.width = narrow.filter(|_| slot == 2);
    label.anchor = Some(Anchor::Point(
        Vec2::new(placed.x + placed.width, placed.y + placed.height / 2.0),
        Vec2::new(1.0, 0.5),
    ));
    Some(holder().name("prompt").child(label))
}
