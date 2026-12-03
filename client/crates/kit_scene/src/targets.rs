//! The things keyboard focus can land on in one frame: the flat layer's controls (buttons,
//! prompt choices, sheet controls, list rows) and, in time, the objects on the table, each in
//! a table group its place maps to. The list is a pure function of the frame and the
//! modal scope, so the host's focus keys and the interface checks read the same list.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::{ElementId, Frame, Place, StateBits};
use kit_ui::layout::Layer;

use crate::hit::{Scratch, bounds, is_within, uncovered_in, visible_bounds};

/// One thing focus can land on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Its element id, which stays the same when the screen is laid out again.
    pub id: ElementId,
    /// Where it is: the flat layer, or the table zone of a scene object.
    pub place: Place,
    /// Its index in `Frame::resolved`, valid for this frame only.
    pub index: u32,
    /// The part of it shown on screen, in logical points: its box cut to its clip.
    pub rect: Rect,
    /// A point inside it where a press reaches it: the centre of its largest uncovered
    /// rectangle (`hit::uncovered`), where the probe driver presses it.
    pub press: Vec2,
    pub group: Group,
}

/// The groups of targets, in the order the group keys walk them: the table's groups first, in
/// the order of their numbers, then the controls at the screen's edge. The toolkit knows no
/// zones, so the owner of the scene maps each place on the table to a table group (for a card
/// game, the player's hand, their side of the table, the shared middle, the opponent's side,
/// the players and the piles, in that order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// A group of table objects; lower numbers are walked first.
    Table(u8),
    /// The controls at the screen's edge, such as the main action button's column, a row of
    /// steps and a settings button.
    Edge,
    /// Everything inside an open modal sheet or menu, the only group while one is open.
    Sheet,
}

/// The part of the screen focus may move in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The whole screen.
    Screen,
    /// The subtree of one modal sheet or menu, named by its element id.
    Within(ElementId),
}

impl Scope {
    /// The scope the layer's focus order keeps to now (`Layer::focus_scope_root`), leaving out
    /// what waits for the table unless the layer is `open`.
    #[must_use]
    pub fn of(layer: &Layer, open: bool) -> Self {
        layer
            .focus_scope_root(open)
            .map_or(Self::Screen, Self::Within)
    }
}

/// Every target of `frame` inside `scope`, in tree order. A control that is disabled, or that
/// something covers wholly, is left out. Inside a sheet or menu that the frame does not draw,
/// there is nothing to focus.
#[must_use]
pub fn focus_targets(frame: &Frame, scope: Scope) -> Vec<Target> {
    let mut targets = Vec::new();
    focus_targets_into(frame, scope, &mut targets, &mut Scratch::default());
    targets
}

/// `focus_targets`, written into `targets` in place of what it held, with each control's press
/// point measured in `scratch`, so that a caller that keeps both buffers between listings
/// allocates only while they grow.
pub fn focus_targets_into(
    frame: &Frame,
    scope: Scope,
    targets: &mut Vec<Target>,
    scratch: &mut Scratch,
) {
    targets.clear();
    let root = match scope {
        Scope::Screen => None,
        Scope::Within(id) => {
            let Some(root) = (frame.resolved.iter())
                .position(|element| element.id == id && element.place == Place::Layer)
            else {
                return;
            };
            Some(root as u32)
        }
    };
    let group = if root.is_some() {
        Group::Sheet
    } else {
        Group::Edge
    };
    for (index, element) in frame.resolved.iter().enumerate() {
        let index = index as u32;
        if element.place != Place::Layer
            || !element.interactive
            || element.state.has(StateBits::DISABLED)
            || root.is_some_and(|root| !is_within(frame, index, root))
        {
            continue;
        }
        let Some(free) = uncovered_in(frame, index, scratch) else {
            continue;
        };
        targets.push(Target {
            id: element.id,
            place: element.place,
            index,
            rect: visible_bounds(element).unwrap_or_else(|| bounds(element)),
            press: Vec2::new(free.x + free.width / 2.0, free.y + free.height / 2.0),
            group,
        });
    }
    // Table objects join the list here, outside a modal scope only, each in the table group
    // the scene's owner maps its place to.
}
