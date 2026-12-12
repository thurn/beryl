//! An element's scroll offset stays with its retained node. Scrolling moves the children
//! under the element's clip when the layer is written, without running layout again.

use glam::Vec2;

use super::{Layer, Node};
use crate::element::{Display, Overflow};
use crate::input::Key;
use crate::scroll::Viewport;
use kit_frame::frame::ElementId;

impl Layer {
    /// The innermost scrollable element at `point`, inside its ancestor clips.
    #[must_use]
    pub fn scroller_at(&self, point: Vec2, open: bool) -> Option<ElementId> {
        self.hit(point, open, |node, _| node.viewport().map(|_| node.id))
    }

    /// The innermost scroll viewport at `point`. For a wheel event, skip viewports that
    /// have no overflow along its axes. This uses the same clips as a press.
    #[must_use]
    pub fn scroll_target_at(
        &self,
        point: Vec2,
        open: bool,
        wheel: Option<Vec2>,
        notch: f32,
    ) -> Option<(ElementId, Viewport)> {
        self.hit(point, open, |node, _| {
            let viewport = node.viewport()?;
            wheel
                .is_none_or(|delta| viewport.takes_wheel(delta, notch))
                .then_some((node.id, viewport))
        })
    }

    /// The innermost scroll viewport containing the focused element that takes `key`.
    #[must_use]
    pub fn scroll_key(&self, key: Key, open: bool, step_points: f32) -> Option<(ElementId, Vec2)> {
        fn find(
            node: &Node,
            focused: ElementId,
            key: Key,
            step_points: f32,
            open: bool,
            parent: Option<(ElementId, Vec2)>,
        ) -> Option<(ElementId, Vec2)> {
            if !node.accepts_input(open) {
                return None;
            }
            let here = node
                .viewport()
                .and_then(|view| view.key(key, step_points))
                .map(|offset| (node.id, offset));
            let nearest = here.or(parent.filter(|_| node.element.anchor.is_none()));
            if node.id == focused {
                return nearest;
            }
            node.children
                .iter()
                .find_map(|child| find(child, focused, key, step_points, open, nearest))
        }
        let focused = self.focused?;
        if let Some(modal) = self.input_modal(open) {
            return find(modal, focused, key, step_points, open, None);
        }
        self.screen
            .iter()
            .chain(self.floats.iter().map(|float| &float.node))
            .find_map(|root| find(root, focused, key, step_points, open, None))
    }

    /// The vertical extent of the visible content in the scroller, in points.
    #[must_use]
    pub fn scroll_window(&self, id: ElementId) -> Option<std::ops::Range<f32>> {
        let area = self.find(id)?;
        Some(area.scroll.y..area.scroll.y + area.rect.height)
    }

    /// The viewport of the element `id`, if it has scrollable overflow.
    #[must_use]
    pub fn scroll_viewport(&self, id: ElementId) -> Option<Viewport> {
        self.screen
            .iter()
            .chain(self.floats.iter().map(|float| &float.node))
            .find_map(|root| root.find(id))?
            .viewport()
    }

    /// The element's current offset, including zero while its content fits.
    #[must_use]
    pub fn scroll_offset(&self, id: ElementId) -> Option<Vec2> {
        self.screen
            .iter()
            .chain(self.floats.iter().map(|float| &float.node))
            .find_map(|root| root.find(id))
            .map(|node| node.scroll)
    }

    /// Sets the offset, clamped to the element's content. Returns whether it changed.
    pub fn set_scroll_offset(&mut self, id: ElementId, offset: Vec2) -> bool {
        let mut roots = self
            .screen
            .iter_mut()
            .chain(self.floats.iter_mut().map(|float| &mut float.node));
        roots
            .find_map(|node| node.find_mut(id))
            .is_some_and(|node| node.set_scroll_offset(offset))
    }

    /// Scrolls an element by `delta` points. Selection in a list uses this to show a row.
    pub fn scroll(&mut self, id: ElementId, delta: Vec2) -> bool {
        let Some(from) = self.scroll_offset(id) else {
            return false;
        };
        self.set_scroll_offset(id, from + delta)
    }

    /// The innermost element at or around `id` that scrolls, with its viewport: the scroll
    /// area that holds `id`.
    #[must_use]
    pub fn scroll_area(&self, id: ElementId) -> Option<(ElementId, Viewport)> {
        let mut path = Vec::new();
        self.path_to(id, &mut path);
        path.iter()
            .rev()
            .take_while(|node| !node.card_popup() || node.viewport().is_some())
            .find_map(|node| node.viewport().map(|view| (node.id, view)))
    }

    /// Scrolls each scroll area that holds `id` as little as shows the whole of it, innermost
    /// first, as the web's `scrollIntoView({ block: "nearest" })` does. An area too small for
    /// it shows its start. Returns whether any offset changed.
    pub fn reveal(&mut self, id: ElementId) -> bool {
        let mut path = Vec::new();
        self.path_to(id, &mut path);
        let Some(target) = path.last() else {
            return false;
        };
        // Each node's `rect` is where layout put it, before any scroll: a box inside a scroll
        // area is at `rect - area.rect` in the area's content.
        let mut shown = target.rect;
        // A dropdown is laid out in its own coordinates and must never
        // reveal one of its rows by scrolling the field behind it.
        let start = path.iter().rposition(|node| node.card_popup()).unwrap_or(0);
        let mut offsets = Vec::new();
        for area in path[start..].iter().rev().skip(1) {
            if area.element.role == kit_frame::frame::Role::Custom("setting") {
                shown = area.rect;
            }
            let limit = area.most_scroll();
            if limit == Vec2::ZERO {
                continue;
            }
            // Keep the ring above the fade and inside the popup rim. If a
            // long explanation cannot fit, reveal the control itself first.
            if area.card_popup() || area.element.name == crate::widgets::amethyst::BODY {
                let gap = kit_base::tokens::space::S + kit_base::tokens::size::AMETHYST_HAIRLINE;
                if shown.height + 2.0 * gap > area.rect.height {
                    shown = target.rect;
                }
                // A pasted list may span many screens. Its first line is
                // a poor scroll target when editing the last visible line.
                if shown.height + 2.0 * gap > area.rect.height
                    && target.element.multiline
                    && let Some(editing) = self.editing.as_ref().filter(|edit| edit.id == id)
                    && let Some(caret) = editing.marks.caret
                {
                    shown.y = target.content.y + caret.y;
                    shown.height = caret.height;
                }
                shown.y -= gap;
                shown.height += 2.0 * gap;
            }
            let start = Vec2::new(shown.x - area.rect.x, shown.y - area.rect.y);
            let end = start + Vec2::new(shown.width, shown.height);
            let size = Vec2::new(area.rect.width, area.rect.height);
            let nearest = |start: f32, end: f32, size: f32, scroll: f32| {
                if start < scroll || end - start > size {
                    start
                } else if end > scroll + size {
                    end - size
                } else {
                    scroll
                }
            };
            let offset = Vec2::new(
                nearest(start.x, end.x, size.x, area.scroll.x),
                nearest(start.y, end.y, size.y, area.scroll.y),
            )
            .clamp(Vec2::ZERO, limit);
            offsets.push((area.id, offset));
            shown = area.rect;
        }
        let mut changed = false;
        for (area, offset) in offsets {
            changed |= self.set_scroll_offset(area, offset);
        }
        changed
    }

    /// The nodes from a root down to `id`, if the screen or a float holds it.
    fn path_to<'a>(&'a self, id: ElementId, path: &mut Vec<&'a Node>) {
        fn visit<'a>(node: &'a Node, id: ElementId, path: &mut Vec<&'a Node>) -> bool {
            path.push(node);
            if node.id == id || node.children.iter().any(|child| visit(child, id, path)) {
                return true;
            }
            path.pop();
            false
        }
        let mut roots = (self.screen.iter()).chain(self.floats.iter().map(|float| &float.node));
        if !roots.any(|root| visit(root, id, path)) {
            path.clear();
        }
    }

    /// Scrolls the screen's element named `name` to the end of its content.
    pub fn scroll_to_end(&mut self, name: &str) {
        fn find<'a>(node: &'a mut Node, name: &str) -> Option<&'a mut Node> {
            if node.is_scroller() && node.element.name == name {
                return Some(node);
            }
            node.children.iter_mut().find_map(|child| find(child, name))
        }
        if let Some(node) = self.screen.as_mut().and_then(|node| find(node, name)) {
            node.set_scroll_offset(node.most_scroll());
        }
    }
}

impl Node {
    pub(super) fn is_scroller(&self) -> bool {
        matches!(
            self.element.style.overflow,
            Overflow::Scroll | Overflow::ScrollX | Overflow::ScrollY
        )
    }

    pub(super) fn viewport(&self) -> Option<Viewport> {
        let limit = self.most_scroll();
        (limit != Vec2::ZERO && self.element.style.display != Display::None).then(|| {
            let view = Viewport::points(
                self.scroll,
                limit,
                Vec2::new(self.rect.width, self.rect.height),
            );
            if self.element.name == crate::widgets::amethyst::BODY {
                view.directional()
            } else {
                view
            }
        })
    }

    fn set_scroll_offset(&mut self, offset: Vec2) -> bool {
        // A short popup clips its heading by a fixed amount.
        if self.card_popup() && self.most_scroll() == Vec2::ZERO {
            return false;
        }
        let offset = offset.clamp(Vec2::ZERO, self.most_scroll());
        let changed = self.scroll != offset;
        self.scroll = offset;
        if changed {
            self.position_bar();
        }
        changed
    }

    /// How far the content reaches beyond the box on each scrollable axis.
    pub(super) fn most_scroll(&self) -> Vec2 {
        match self.element.style.overflow {
            Overflow::Scroll => self.scroll_room,
            Overflow::ScrollX => self.scroll_room * Vec2::X,
            Overflow::ScrollY => self.scroll_room * Vec2::Y,
            Overflow::Clip | Overflow::Visible => Vec2::ZERO,
        }
    }
}
