//! Keyboard focus (docs/vellum-3d.md, "Elements"): one element of the screen at a time takes
//! the keys. A press on an element with `focus: true` or a focus message gives it the focus,
//! Tab and Shift+Tab move it among the focusable elements in tree order, as a browser moves it
//! among buttons and fields, and Return presses the focused element. While a sheet or menu that
//! holds the focus is shown (`Element::holds_focus`, or a context menu), Tab moves only among
//! the elements inside it, as a modal dialog keeps the browser's focus.

use glam::Vec2;

use super::{Layer, Node};
use crate::element::{Action, Anchor, Display};
use crate::input::{Key, KeyCode, KeyPhase};
use kit_frame::frame::ElementId;

/// An enabled control in the active scope, even if it is scrolled out of view.
/// The rectangle is in layout coordinates before scrolling. Controls in the
/// same viewport have the same origin, so a caller can compare entire rows.
#[derive(Clone, Copy)]
pub struct FocusStop {
    pub id: ElementId,
    pub rect: crate::input::Rect,
    pub group: Option<ElementId>,
    /// The innermost scroll area and the control's top within its content.
    pub area: Option<(ElementId, f32)>,
}

impl Layer {
    /// Lists the active controls in reading order. A screen can mark sections
    /// of that order for group navigation independently of scroll boundaries.
    #[must_use]
    pub fn focus_stops(
        &self,
        open: bool,
        group: impl Fn(&crate::element::Element) -> bool,
    ) -> Vec<FocusStop> {
        fn visit(
            node: &Node,
            open: bool,
            group: &impl Fn(&crate::element::Element) -> bool,
            mut section: Option<ElementId>,
            mut area: Option<(ElementId, f32)>,
            stops: &mut Vec<FocusStop>,
        ) {
            if !node.accepts_input(open)
                || (node.element.anchor == Some(Anchor::Submenu) && !node.shown)
            {
                return;
            }
            if group(&node.element) {
                section = Some(node.id);
            }
            if node.is_scroller() {
                area = Some((node.id, node.rect.y));
            }
            if node.element.enabled
                && node.focusable()
                && (node.element.press.is_some() || node.element.field.is_some())
            {
                stops.push(FocusStop {
                    id: node.id,
                    rect: node.rect,
                    group: section,
                    area: area.map(|(id, top)| (id, node.rect.y - top)),
                });
            }
            for child in &node.children {
                visit(child, open, group, section, area, stops);
            }
        }
        let mut stops = Vec::new();
        if let Some(root) = self.keyboard_root(open) {
            visit(
                focus_scope(root, open),
                open,
                &group,
                None,
                None,
                &mut stops,
            );
        }
        stops
    }

    /// The focused element, if any.
    #[must_use]
    pub fn focused(&self) -> Option<ElementId> {
        self.focused
    }

    /// Shows or hides the focus ring on the focused element (`panel::panel`), which is shown
    /// only while the player moves the focus with keys or a controller, so that a press with the
    /// pointer leaves no ring behind. Returns whether this changed it.
    pub fn show_focus(&mut self, shown: bool) -> bool {
        std::mem::replace(&mut self.focus_shown, shown) != shown
    }

    /// Gives the focus to the element `id`, or takes it away with `None`.
    pub fn focus(&mut self, id: Option<ElementId>) {
        self.focused = id;
        self.follow_focus();
    }

    /// Gives the focus to the text field named `name`, if the screen has one, as an
    /// `autoFocus` field takes it when it appears.
    pub fn focus_field(&mut self, name: &str) {
        fn search(node: &Node, name: &str) -> Option<ElementId> {
            if node.element.field.is_some() && node.element.name == name {
                return Some(node.id);
            }
            node.children.iter().find_map(|child| search(child, name))
        }
        if let Some(id) = self
            .keyboard_root(true)
            .and_then(|screen| search(screen, name))
        {
            self.focus(Some(id));
        }
    }

    /// The innermost element at `point` that takes the focus when pressed, leaving out what
    /// waits for the table (`Element::waits`) unless the layer is `open`.
    #[must_use]
    pub fn focusable_at(&self, point: Vec2, open: bool) -> Option<ElementId> {
        self.hit(point, open, |node, _| node.element.focus.then_some(node.id))
    }

    /// The topmost visible overlay that owns input: a modal child of the screen, or the screen
    /// itself when it is modal.
    pub(super) fn input_modal(&self, open: bool) -> Option<&Node> {
        let screen = self.screen.as_ref()?;
        screen
            .children
            .iter()
            .rev()
            .find(|node| node.element.modal && node.accepts_input(open))
            .or_else(|| (screen.element.modal && screen.accepts_input(open)).then_some(screen))
    }

    /// The part of the screen that takes keyboard input.
    pub(super) fn keyboard_root(&self, open: bool) -> Option<&Node> {
        self.input_modal(open).or(self.screen.as_ref())
    }

    /// The element the focus order stays inside (`focus_scope`): the sheet or menu that holds
    /// the focus, or the modal overlay that owns input, or `None` when the whole screen takes
    /// keys. A caller that lists what focus can land on keeps to this element's subtree.
    #[must_use]
    pub fn focus_scope_root(&self, open: bool) -> Option<ElementId> {
        let screen = self.screen.as_ref()?;
        let scope = focus_scope(self.keyboard_root(open)?, open);
        (!std::ptr::eq(scope, screen) || scope.element.holds_focus || scope.element.modal)
            .then_some(scope.id)
    }

    pub(super) fn focused_node(&self, open: bool) -> Option<&Node> {
        self.keyboard_root(open)?.input_node(self.focused?, open)
    }

    /// Whether the focused element is a control that Space and Return act on: a text field, or
    /// an element with a press, enabled or not. A list (`widgets::list`) takes the focus when
    /// one of its rows is pressed only so that the arrow and page keys move through it, and it
    /// has no press, so it is not such a control.
    #[must_use]
    pub fn focused_control(&self, open: bool) -> bool {
        self.focused_node(open)
            .is_some_and(|node| node.element.field.is_some() || node.element.press.is_some())
    }

    /// Moves the focus to the next focusable element in tree order, or the one before if not
    /// `forward`, going round from the last to the first, among the elements of the sheet or
    /// menu that holds the focus (`focus_scope`), or else the part of the screen that takes
    /// keys. With nothing focused there, it goes to the first, or the last. Allocates nothing.
    pub fn move_focus(&mut self, forward: bool, open: bool) {
        /// Calls `visit` on every visible focusable node, in tree order.
        fn each(node: &Node, open: bool, visit: &mut impl FnMut(ElementId)) {
            if !node.accepts_input(open) {
                return;
            }
            if node.focusable() {
                visit(node.id);
            }
            for child in &node.children {
                each(child, open, visit);
            }
        }
        let Some(screen) = self.keyboard_root(open).map(|root| focus_scope(root, open)) else {
            return;
        };
        let current = self.focused;
        let (mut first, mut last, mut before, mut after) = (None, None, None, None);
        let mut passed = false;
        each(screen, open, &mut |id| {
            first = first.or(Some(id));
            last = Some(id);
            if Some(id) == current {
                passed = true;
            } else if passed {
                after = after.or(Some(id));
            } else {
                before = Some(id);
            }
        });
        let next = match (forward, passed) {
            (true, true) => after.or(first),
            (false, true) => before.or(last),
            (true, false) => first,
            (false, false) => last,
        };
        self.focused = next;
        self.follow_focus();
    }

    /// What pressing the focused element means, if it is enabled and has a press.
    #[must_use]
    pub fn focused_press(&self, open: bool) -> Option<Action> {
        let node = self.focused_node(open)?;
        (node.element.enabled)
            .then(|| node.element.press.clone())
            .flatten()
    }

    /// The press Escape sends: one that closes the open context menu, or else the press of the
    /// last enabled dismiss button on the screen. Older sheets identify that
    /// button by its name, `close`.
    #[must_use]
    pub fn close_press(&self, open: bool) -> Option<Action> {
        fn search(node: &Node, open: bool) -> Option<Action> {
            if !node.accepts_input(open) {
                return None;
            }
            (node.children.iter().rev())
                .find_map(|child| search(child, open))
                .or_else(|| {
                    let element = &node.element;
                    ((element.dismisses || element.name == "close") && element.enabled)
                        .then(|| element.press.clone())
                        .flatten()
                })
        }
        if self.input_modal(open).is_none()
            && let Some(action) = self.menu_close_press()
        {
            return Some(action);
        }
        search(self.keyboard_root(open)?, open)
    }

    /// The press a first press of Escape sends (`close_press`); `None` for any other key.
    #[must_use]
    pub fn dismiss_press(&self, key: &Key, open: bool) -> Option<Action> {
        (key.code == KeyCode::Escape && key.phase == KeyPhase::Down)
            .then(|| self.close_press(open))
            .flatten()
    }

    /// What pressing the screen's element `id` means, enabled or not, if it has a press: how a
    /// caller that knows a control by what it does, such as the main action button, finds its id.
    #[must_use]
    pub fn press_of(&self, id: ElementId) -> Option<&Action> {
        self.find(id)?.element.press.as_ref()
    }

    /// The screen's node `id`.
    pub(super) fn find(&self, id: ElementId) -> Option<&Node> {
        self.screen.as_ref().and_then(|node| node.find(id))
    }
}

/// The node the focus order stays inside: the last node under `root` that takes input, in
/// tree order, that holds the focus (`Element::holds_focus`) or is a context menu, or else
/// `root`.
fn focus_scope(root: &Node, open: bool) -> &Node {
    fn last(node: &Node, open: bool) -> Option<&Node> {
        if !node.accepts_input(open) {
            return None;
        }
        (node.children.iter().rev())
            .find_map(|child| last(child, open))
            .or_else(|| {
                let element = &node.element;
                (element.holds_focus
                    || matches!(element.anchor, Some(Anchor::Menu(_) | Anchor::Dropdown)))
                .then_some(node)
            })
    }
    last(root, open).unwrap_or(root)
}

impl Node {
    pub(super) fn accepts_input(&self, open: bool) -> bool {
        self.element.style.display != Display::None && (open || !self.element.waits)
    }

    pub(super) fn input_node(&self, id: ElementId, open: bool) -> Option<&Self> {
        if !self.accepts_input(open) {
            return None;
        }
        if self.id == id {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.input_node(id, open))
    }

    /// Whether Tab may give this node the focus: it takes keys, or a press on it does something
    /// now, as a browser's tab order holds fields and enabled buttons.
    pub(super) fn focusable(&self) -> bool {
        let element = &self.element;
        element.focus || (element.press.is_some() && element.enabled)
    }
}
