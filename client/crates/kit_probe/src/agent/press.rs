//! What a player can press in a frame, and where: the list the reachability check judges
//! (`checks::reachable`) and the autoplayer (`beryl_client::autoplay`) chooses among.

use glam::Vec2;

use kit_frame::frame::Frame;
use kit_scene::hit::{bounds, hit, is_within, visible_bounds};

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
/// leaves visible, if a hit test there finds it or something inside it. None when something
/// else takes a press there, which the reachability check reports for a flat-layer element.
#[must_use]
pub fn press_point(frame: &Frame, index: u32) -> Option<Vec2> {
    let element = &frame.resolved[index as usize];
    let rect = visible_bounds(element).unwrap_or_else(|| bounds(element));
    let centre = Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    hit(frame, centre)
        .is_some_and(|at| is_within(frame, at, index))
        .then_some(centre)
}
