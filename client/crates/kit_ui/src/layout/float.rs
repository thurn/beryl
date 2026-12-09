//! The flat layer's floats (docs/vellum-3d.md, "Floats"): small elements placed at a point of
//! the window, such as the turn banner, a life total or the count on a pile, outside the flex
//! flow that places the screen. Each float is a taffy tree of its own, laid out at its
//! content's size, so a float never moves the prompt bar. Where it stands, how opaque it is and
//! the color of its text are its look, which can change on every frame without laying anything
//! out.

use glam::Vec2;
use kit_frame::frame::{Anchor, ElementId};

use super::{CONTENT, Layer, Node, compute, compute_anchored, want_node};
use crate::element::{Element, FloatId};
use crate::input::Rect;

/// Where a float stands and how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatLook {
    /// The point of the window the float stands at, in logical points.
    pub point: Vec2,
    /// Which point of the float's box lies at `point`: (0, 0) is its top left corner, (0.5, 0.5)
    /// its centre and (1, 1) its bottom right corner.
    pub anchor: Vec2,
    /// How opaque every part of the float is, from 0 to 1.
    pub opacity: f32,
    /// The color of the float's text in place of the design tokens' type color, if any.
    pub tint: Option<[u8; 4]>,
    /// How much larger than laid out the float is drawn, about its centre.
    pub scale: f32,
    /// How far through the float's animation its layered icons have turned, from 0 to 1.
    pub icon_progress: f32,
}

impl Default for FloatLook {
    /// At the window's top left corner, opaque, with its usual colors.
    fn default() -> Self {
        Self {
            point: Vec2::ZERO,
            anchor: Vec2::ZERO,
            opacity: 1.0,
            tint: None,
            scale: 1.0,
            icon_progress: 0.0,
        }
    }
}

impl FloatLook {
    /// Where the top left corner of a box of `size` stands under this look.
    pub(super) fn corner(&self, size: Vec2) -> Vec2 {
        self.point - self.anchor * size
    }
}

/// One float: its element tree, laid out with its top left corner at (0, 0), and its look.
#[derive(Debug)]
pub(super) struct Float {
    pub id: FloatId,
    pub node: Node,
    pub look: FloatLook,
    pub binding: Option<Anchor>,
    pub placed: Option<Vec2>,
    /// The key it was prepared under, if `show_prepared` showed it.
    pub key: Option<u64>,
}

/// An element laid out ahead as what the float `id` shows under `key`.
#[derive(Debug)]
pub(super) struct Prepared {
    pub id: FloatId,
    pub key: u64,
    pub node: Node,
}

impl Float {
    /// Where the float's top left corner stands on screen.
    pub fn corner(&self) -> Option<Vec2> {
        if self.binding.is_some() {
            return self.placed;
        }
        Some(self.look.corner(self.size()))
    }

    pub fn size(&self) -> Vec2 {
        let rect = self.node.rect;
        Vec2::new(rect.width, rect.height)
    }
}

impl Layer {
    /// The laid-out size of the element currently shown in a float.
    #[must_use]
    pub fn float_size(&self, id: FloatId) -> Option<Vec2> {
        let index = self
            .floats
            .binary_search_by_key(&id, |float| float.id)
            .ok()?;
        Some(self.floats[index].size())
    }

    /// Copies the element tree currently shown in a float for inspection.
    #[must_use]
    pub fn float_element(&self, id: FloatId) -> Option<Element> {
        fn copy(node: &Node) -> Element {
            node.element
                .clone()
                .children(node.children.iter().map(copy))
        }
        let index = self
            .floats
            .binary_search_by_key(&id, |float| float.id)
            .ok()?;
        Some(copy(&self.floats[index].node))
    }

    /// Shows `element` as the float `id`, or removes that float. The element is matched against
    /// the one the float had, as `show` matches a screen: an equal element keeps its layout and
    /// its laid-out text. A new float takes the default look until `set_float_look` gives it
    /// another; a float that is kept keeps its look.
    ///
    /// # Panics
    ///
    /// If the float presents a table object. Show hosts belong to the screen.
    pub fn float(&mut self, id: FloatId, element: Option<Element>) {
        if let Some(element) = &element {
            super::objects::validate_float(element);
        }
        let at = self.floats.binary_search_by_key(&id, |float| float.id);
        match (at, element) {
            (Ok(index), Some(element)) => {
                let Float {
                    node,
                    look,
                    binding,
                    placed,
                    ..
                } = self.floats.remove(index);
                let node = self.reconcile(Some(node), element);
                self.floats.insert(
                    index,
                    Float {
                        id,
                        node,
                        look,
                        binding,
                        placed,
                        key: None,
                    },
                );
            }
            (Err(index), Some(element)) => {
                let node = self.reconcile(None, element);
                self.floats.insert(
                    index,
                    Float {
                        id,
                        node,
                        look: FloatLook::default(),
                        binding: None,
                        placed: None,
                        key: None,
                    },
                );
            }
            (Ok(index), None) => {
                let float = self.floats.remove(index);
                self.remove_layout(&float.node);
            }
            (Err(_), None) => {}
        }
        self.relayout();
    }

    /// Sets where the float `id` stands and how it is drawn. It lays nothing out and allocates
    /// nothing, so a client may call it on every frame to move or fade a float. A float not
    /// shown has no look to set, and the call does nothing.
    pub fn set_float_look(&mut self, id: FloatId, look: FloatLook) {
        if let Ok(index) = self.floats.binary_search_by_key(&id, |float| float.id) {
            let float = &mut self.floats[index];
            float.look = look;
            float.binding = None;
        }
    }

    /// Gives a shown float a scene anchor and its paint properties.
    pub fn anchor_float(&mut self, id: FloatId, anchor: Anchor, look: FloatLook) {
        if let Ok(index) = self.floats.binary_search_by_key(&id, |float| float.id) {
            let float = &mut self.floats[index];
            float.binding = Some(anchor);
            float.look = look;
        }
    }

    /// Whether a line of the shown screen's text stands in `rect`, in logical points: the box
    /// its text is laid out in meets `rect`. A float that only marks the moment, such as the
    /// step banner, asks this so that it can stand down rather than cover the words of a prompt.
    /// Lays out nothing and allocates nothing.
    #[must_use]
    pub fn screen_text_meets(&self, rect: Rect) -> bool {
        (self.screen.as_ref()).is_some_and(|node| text_meets(node, rect, Vec2::ZERO))
    }

    /// Whether a line of text of the float `id`, when shown and placed, meets `rect` in logical
    /// points. Lays out nothing and allocates nothing.
    #[must_use]
    pub fn float_text_meets(&self, id: FloatId, rect: Rect) -> bool {
        let Ok(index) = self.floats.binary_search_by_key(&id, |float| float.id) else {
            return false;
        };
        let float = &self.floats[index];
        (float.look.opacity > 0.0)
            .then(|| float.corner())
            .flatten()
            .is_some_and(|corner| text_meets(&float.node, rect, corner))
    }

    /// Visits each live control (element that takes a press or focus, excluding `Role::Card`,
    /// `Display::None`, and `LayerDepth::Foreground` subtrees) in the current screen and in floats
    /// other than `skip_float`, plus laid-out text in the current screen (such as prompt titles)
    /// and the frame-rate readout float, passing its element ID and rest layout box in logical
    /// points to `found`. An anchored element that has no place on the window is left out. A box
    /// is where the layout puts the control at rest: it leaves out a transition's motion and a
    /// list's scroll. Lays out nothing and allocates nothing.
    pub fn live_controls(&self, skip_float: FloatId, mut found: impl FnMut(ElementId, Rect)) {
        fn visit(
            node: &Node,
            shift: Vec2,
            include_text: bool,
            found: &mut impl FnMut(ElementId, Rect),
        ) {
            if node.element.style.display == crate::element::Display::None
                || node.element.layer_depth == crate::element::LayerDepth::Foreground
            {
                return;
            }
            // An anchored node and what it holds are laid out as a tree of their own, from the
            // window's corner, and drawn moved to the anchored node's corner (`text_meets`).
            let shift = match node.element.anchor {
                Some(_) => match node.corner() {
                    Some(corner) => corner - Vec2::new(node.rect.x, node.rect.y),
                    None => return,
                },
                None => shift,
            };
            if (node.element.press.is_some()
                || node.element.focus
                || (include_text && node.block.is_some()))
                && node.element.role != kit_frame::frame::Role::Card
                && node.rect.width > 0.0
                && node.rect.height > 0.0
            {
                found(
                    node.id,
                    Rect {
                        x: node.rect.x + shift.x,
                        y: node.rect.y + shift.y,
                        ..node.rect
                    },
                );
            }
            for child in &node.children {
                visit(child, shift, include_text, found);
            }
        }
        if let Some(node) = &self.screen {
            visit(node, Vec2::ZERO, true, &mut found);
        }
        for float in &self.floats {
            if float.id == skip_float {
                continue;
            }
            if let Some(corner) = float.corner() {
                let include_text = float.id == crate::element::floats::FRAME_RATES;
                visit(&float.node, corner, include_text, &mut found);
            }
        }
    }

    /// Whether a line of text of the element prepared for the float `id` under `key`, shown or not, would
    /// meet `rect`, in logical points, if the float's top left corner stood at `corner`. A float
    /// asks this before it shows, so that it can stand down rather than cover another float.
    /// Lays out nothing and allocates nothing.
    #[must_use]
    pub fn prepared_text_meets(&self, id: FloatId, key: u64, corner: Vec2, rect: Rect) -> bool {
        let held = (self.prepared.iter())
            .find(|p| p.id == id && p.key == key)
            .map(|p| &p.node)
            .or_else(|| {
                (self.floats.iter())
                    .find(|float| float.id == id && float.key == Some(key))
                    .map(|float| &float.node)
            });
        held.is_some_and(|node| text_meets(node, rect, corner))
    }

    /// The box of the float `id`, in logical points, when it is shown and placed.
    #[must_use]
    pub fn float_rect(&self, id: FloatId) -> Option<Rect> {
        let index = self
            .floats
            .binary_search_by_key(&id, |float| float.id)
            .ok()?;
        let float = &self.floats[index];
        let (corner, size) = (float.corner()?, float.size());
        Some(Rect {
            x: corner.x,
            y: corner.y,
            width: size.x,
            height: size.y,
        })
    }

    /// Updates the prepared floats from the scene's anchor pass. A float
    /// without a target has no box to paint or hit.
    pub fn place_float_anchors(&mut self, place: impl Fn(&Anchor, Vec2) -> Option<Vec2>) {
        for float in &mut self.floats {
            if let Some(anchor) = &float.binding {
                float.placed = place(anchor, float.size());
            }
        }
    }

    /// Lays the element `element` makes out now as what the float `id` shows under `key`, which
    /// `show_prepared` can then show in a frame with no layout and no allocation. Does nothing,
    /// and makes no element, when the float already holds one under `key`, shown or not.
    ///
    /// # Panics
    ///
    /// If the prepared float presents a table object.
    pub fn prepare(&mut self, id: FloatId, key: u64, element: impl FnOnce() -> Element) {
        let held = self.prepared.iter().any(|p| p.id == id && p.key == key)
            || (self.floats.iter()).any(|float| float.id == id && float.key == Some(key));
        if held {
            return;
        }
        let element = element();
        super::objects::validate_float(&element);
        let mut node = self.reconcile(None, element);
        self.layout_nodes += self.dirty(&node);
        compute(&mut self.taffy, &mut self.text, node.taffy, CONTENT);
        compute_anchored(&mut self.taffy, &mut self.text, &node);
        self.place(&mut node, Vec2::ZERO, false, false);
        self.text_runs += self.text.take_runs();
        want_node(&node, self.window.scale, &mut self.glyphs);
        self.prepared.push(Prepared { id, key, node });
        // Room for every prepared element to be shown, and for every shown one to come back,
        // so that `show_prepared` never grows either list.
        let total = self.prepared.len() + self.floats.len();
        self.prepared.reserve(total - self.prepared.len());
        self.floats.reserve(total - self.floats.len());
    }

    /// Drops the elements prepared for the float `id`, and not shown, whose keys `keep` refuses.
    pub fn forget_prepared(&mut self, id: FloatId, keep: impl Fn(u64) -> bool) {
        let mut index = 0;
        while index < self.prepared.len() {
            let prepared = &self.prepared[index];
            if prepared.id == id && !keep(prepared.key) {
                let prepared = self.prepared.swap_remove(index);
                self.remove_layout(&prepared.node);
            } else {
                index += 1;
            }
        }
    }

    /// Shows as the float `id` the element prepared for it under `key`, or with no key, shows
    /// nothing there. A float already shown keeps its look, and the element it showed goes
    /// back among the prepared if it was prepared. Lays out nothing and allocates nothing.
    /// Returns false, and changes nothing, when nothing is prepared under `key`.
    pub fn show_prepared(&mut self, id: FloatId, key: Option<u64>) -> bool {
        let at = self.floats.binary_search_by_key(&id, |float| float.id);
        if let Ok(index) = at
            && self.floats[index].key == key
        {
            return true;
        }
        let incoming = match key {
            Some(key) => {
                let Some(found) = (self.prepared.iter()).position(|p| p.id == id && p.key == key)
                else {
                    return false;
                };
                Some(self.prepared.swap_remove(found))
            }
            None => None,
        };
        match (at, incoming) {
            (Ok(index), Some(incoming)) => {
                let float = &mut self.floats[index];
                let node = std::mem::replace(&mut float.node, incoming.node);
                let key = float.key.replace(incoming.key);
                self.stash(id, key, node);
            }
            (Err(index), Some(incoming)) => self.floats.insert(
                index,
                Float {
                    id,
                    node: incoming.node,
                    look: FloatLook::default(),
                    binding: None,
                    placed: None,
                    key: Some(incoming.key),
                },
            ),
            (Ok(index), None) => {
                let float = self.floats.remove(index);
                self.stash(id, float.key, float.node);
            }
            (Err(_), None) => {}
        }
        true
    }

    /// Keeps `node`, which the float `id` no longer shows, among the prepared if it was prepared
    /// under a key, and otherwise takes it out of the tree.
    fn stash(&mut self, id: FloatId, key: Option<u64>, node: Node) {
        match key {
            Some(key) => self.prepared.push(Prepared { id, key, node }),
            None => self.remove_layout(&node),
        }
    }
}

/// Whether a line of text in `node`, drawn moved by `shift`, meets `rect`: the box its text is
/// laid out in overlaps it.
fn text_meets(node: &Node, rect: Rect, shift: Vec2) -> bool {
    // An anchored node and what it holds are laid out as a tree of their own, from the
    // window's corner, and drawn moved to the anchored node's corner.
    let shift = match node.element.anchor {
        Some(_) => match node.corner() {
            Some(corner) => corner - Vec2::new(node.rect.x, node.rect.y),
            None => return false,
        },
        None => shift,
    };
    let (x, y) = (node.content.x + shift.x, node.content.y + shift.y);
    let text = node.block.is_some()
        && node.content.width > 0.0
        && node.content.height > 0.0
        && x < rect.x + rect.width
        && rect.x < x + node.content.width
        && y < rect.y + rect.height
        && rect.y < y + node.content.height;
    text || (node.children.iter()).any(|child| text_meets(child, rect, shift))
}
