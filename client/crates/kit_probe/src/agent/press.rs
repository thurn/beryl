//! What a player can press in a frame, and where: the list the reachability check judges
//! (`checks::reachable`) and the autoplayer (`vellum_client::autoplay`) chooses among.

use glam::Vec2;

use kit_frame::frame::{Frame, Role};
use kit_scene::hit::{bounds, free_rect, hit, is_within, visible_bounds};
use kit_ui::input::Size;

/// The indexes in `frame.resolved` of what a player can press: every interactive element, in
/// drawing order.
pub fn pressable(frame: &Frame) -> impl Iterator<Item = u32> + '_ {
    frame
        .resolved
        .iter()
        .enumerate()
        .filter(|(_, element)| element.interactive)
        .map(|(index, _)| index as u32)
}

/// Where a press on the element at `index` lands: the centre of the part of it that its clip
/// leaves visible, if a hit test there finds it or something inside it. For a card whose centre
/// is covered by a neighbour (such as in a fanned hand or an overlapped row), falls back to an
/// uncovered point inside it. None when something else takes every press there, which the
/// reachability check reports for a flat-layer element.
#[must_use]
pub fn press_point(frame: &Frame, index: u32) -> Option<Vec2> {
    let element = &frame.resolved[index as usize];
    let rect = visible_bounds(element).unwrap_or_else(|| bounds(element));
    let centre = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    if hit(frame, centre).is_some_and(|at| is_within(frame, at, index)) {
        return Some(centre);
    }
    if element.role != Role::Card {
        return None;
    }
    // Fanned hands and overlapped rows cover the right half of every card except the last,
    // leaving a visible strip on the left (or top/right). Try a few cheap points before
    // building the full overlap grid.
    let probes = [
        (0.15, 0.5),
        (0.25, 0.5),
        (0.15, 0.25),
        (0.25, 0.25),
        (0.85, 0.5),
        (0.5, 0.15),
    ];
    for (fx, fy) in probes {
        let point = Vec2::new(rect.x + rect.width * fx, rect.y + rect.height * fy);
        if hit(frame, point).is_some_and(|at| is_within(frame, at, index)) {
            return Some(point);
        }
    }
    let free = free_rect(
        frame,
        index,
        Size {
            width: 1.0,
            height: 1.0,
        },
    )?;
    let point = Vec2::new(free.x + free.width / 2.0, free.y + free.height / 2.0);
    hit(frame, point)
        .is_some_and(|at| is_within(frame, at, index))
        .then_some(point)
}
