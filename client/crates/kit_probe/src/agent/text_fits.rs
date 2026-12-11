//! The "text fits" interface check (docs/vellum-3d.md, "Interface checks"): a line of text
//! cut off by its box, by the window's edge or by what the system draws over the window's edges
//! cannot be read.

use super::checks::{fault, subject};
use super::fault::{Context, Fault, Rule};
use kit_frame::frame::{Frame, Place, Role};
use kit_scene::hit::{bounds, contains, intersection};
use kit_ui::input::Rect;

/// Text fits: no laid-out line of text reaches outside its element's box, as a line wider than
/// the box, or lines that together are taller than it, would. Nor does the part of a line its
/// clip shows reach past the window's edge: a box sized to its text fits the text however wide it
/// is, so a line too wide for a phone otherwise passes while the window cuts off its ends. A
/// line of the flat layer that is not on a card must also stay inside the window's safe area,
/// since what the system draws over its edges hides the line as the edge would: a prompt's title
/// drawn at the top of a laptop's window in full screen sits under the camera notch. A card's
/// text is left to the card, which a hand holds partly past the edge on purpose ("on screen"),
/// and so is text no more opaque than `context.audit.transparent`, which is not seen. Half a
/// point of slack allows for rounding where a line meets the edge exactly.
#[must_use]
pub fn text_fits(frame: &Frame, context: &Context) -> Vec<Fault> {
    let window = Rect {
        x: -0.5,
        y: -0.5,
        width: context.size.width + 1.0,
        height: context.size.height + 1.0,
    };
    let inset = context.safe_area;
    let safe = Rect {
        x: window.x + inset.left,
        y: window.y + inset.top,
        width: window.width - inset.left - inset.right,
        height: window.height - inset.top - inset.bottom,
    };
    frame
        .lines
        .iter()
        .filter_map(|line| {
            let element = &frame.resolved[line.element as usize];
            let shown = element
                .clip
                .map_or(Some(line.rect), |clip| intersection(line.rect, clip));
            let kept_safe = element.place == Place::Layer
                && element.opacity > context.audit.transparent
                && !on_card(frame, line.element);
            let place = if !contains(bounds(element), line.rect) {
                "its box"
            } else if shown.is_some_and(|shown| !contains(window, shown)) {
                "the window"
            } else if kept_safe && shown.is_some_and(|shown| !contains(safe, shown)) {
                "the safe area"
            } else {
                return None;
            };
            let subject = subject(frame, line.element);
            Some(fault(
                Rule::TextFits,
                context,
                format!(
                    "a line of {}'s text ({}) reaches outside {place}",
                    subject.describe(),
                    super::fault::rect_text(line.rect)
                ),
                vec![subject],
            ))
        })
        .collect()
}

/// Whether the element at `index` is a card or lies inside one.
fn on_card(frame: &Frame, index: u32) -> bool {
    let mut at = index;
    while at != u32::MAX {
        let element = &frame.resolved[at as usize];
        if element.role == Role::Card {
            return true;
        }
        at = element.parent;
    }
    false
}
