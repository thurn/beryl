//! What a press can aim at in a frame: every interactive element, and the point of the window
//! a press on it lands on. The reachability check (`checks::reachable`) judges each of these,
//! and the autoplayer (`beryl_client::autoplay`) picks its presses from the same list.

use glam::Vec2;

use super::checks::interactive;
use kit_frame::frame::{Frame, Role};
use kit_scene::hit::{bounds, visible_bounds};

/// One element a press can aim at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressable {
    /// Its index in `Frame::resolved`.
    pub index: u32,
    pub role: Role,
    /// Where a press on it lands, in logical points: the centre of the part of its box that
    /// its clip leaves visible, so that a row scrolled half out of its list is pressed on the
    /// part the list still shows.
    pub at: Vec2,
}

/// Every interactive element of `frame`, in the order the frame resolves them.
#[must_use]
pub fn pressable(frame: &Frame) -> Vec<Pressable> {
    interactive(frame)
        .map(|index| {
            let element = &frame.resolved[index as usize];
            let rect = visible_bounds(element).unwrap_or_else(|| bounds(element));
            Pressable {
                index,
                role: element.role,
                at: Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
            }
        })
        .collect()
}
