//! Tooltips (docs/vellum-3d.md, "Widgets"): words that explain the element the pointer rests
//! on. A tooltip is an element anywhere in the screen's tree, anchored `Anchor::Tip` and named
//! `tooltip <name>` for the element named `<name>` that it explains (`widgets::tooltip`). It is
//! hidden until the pointer rests on its target for the delay in `flat.json`. A hover tip
//! appears immediately and can prefer the space below its target, as `.tip-below` does in
//! `ui/src/design/components/tips.css`. Each tip is centred on its target with the configured gap and takes no
//! presses, and it stands past any control beside its target that it would otherwise cover.

use glam::Vec2;

use super::{Layer, menu::fit, write::intersection, write::pressable};
use crate::element::{Anchor, Display, TipSide};
use crate::input::Rect;
use kit_frame::frame::{Anchor as SceneAnchor, AnchorBox, ElementId, FrameBuilder, NodeRef, Role};

/// What a tooltip's name starts with, before the name of the element it explains.
pub const TIP_PREFIX: &str = "tooltip ";

/// The tooltip of the element the pointer is on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Resting {
    pub(super) tooltip: ElementId,
    /// The id of the current target, whose box can move after the wait starts.
    target: ElementId,
    side: Option<TipSide>,
    /// When the pointer came onto that element: the `now` of the first frame after it did.
    since: Option<u64>,
    shown: bool,
}

impl Layer {
    /// Takes where the pointer is, or `None` once it has left the window or a finger has
    /// lifted; the screen's elements that wait for the table (`Element::waits`) count only while it is `open`. A menu row it comes onto is highlighted
    /// (`menu`), and the tooltip of the element it comes onto starts to wait; the next frame
    /// starts the wait's clock (`tick`).
    pub fn hover(&mut self, point: Option<Vec2>, open: bool) {
        let row = point.and_then(|point| {
            self.hit(point, open, |node, _| {
                (node.element.role == Role::MenuItem).then_some(node.id)
            })
        });
        let wanted = point.and_then(|point| {
            self.hit(point, open, |node, _| {
                let tooltip = self.tooltip_of(&node.element.name, node.element.role)?;
                Some((tooltip, node.id))
            })
        });
        self.hover_target(row, wanted);
    }

    /// Keyboard and controller focus can open the same hint as a pointer.
    /// A change of focus also clears a former pointer target.
    pub fn focus_tip(&mut self) {
        let wanted = self.focused.and_then(|id| {
            let node = self.find(id)?;
            let tip = self.tooltip_of(&node.element.name, node.element.role)?;
            Some((tip, id))
        });
        self.hover_target(None, wanted);
    }

    /// Updates hover presentation from the pointer's already resolved screen node.
    pub fn hover_target(&mut self, row: Option<ElementId>, wanted: Option<(ElementId, ElementId)>) {
        if row != self.pointed {
            self.pointed = row;
            if let Some(row) = row {
                self.point_at_row(row);
            }
        }
        let current = self.tip.map(|tip| (tip.tooltip, tip.target));
        if wanted == current {
            return;
        }
        self.tip = wanted.and_then(|(tooltip, target)| {
            let node = self.screen.as_ref()?.find(tooltip)?;
            let Some(Anchor::Tip(placement)) = node.element.anchor else {
                return None;
            };
            Some(Resting {
                tooltip,
                target,
                side: placement.map(|placement| placement.side),
                since: None,
                shown: false,
            })
        });
        self.prepare_tip();
    }

    /// Starts the clock of a tooltip that began to wait since the last frame, and shows the
    /// tooltip whose wait is over. Called by `tick` on every frame; allocates nothing.
    pub(super) fn tick_tip(&mut self, now: u64) {
        let Some(tip) = &mut self.tip else {
            return;
        };
        let since = *tip.since.get_or_insert(now);
        if tip.shown
            || (tip.side.is_none() && now.saturating_sub(since) < self.tuning.tooltip.delay_ns())
        {
            return;
        }
        tip.shown = true;
        let tooltip = tip.tooltip;
        self.show_tip(tooltip);
    }

    /// When the tooltip that is waiting will show, in nanoseconds since the client started, so
    /// that the client asks for a frame then; `None` with none waiting.
    #[must_use]
    pub fn tip_due(&self) -> Option<u64> {
        let tip = self.tip.as_ref()?;
        if tip.shown {
            // A playing phase can replace the words under a stationary pointer.
            let node = self.find(tip.tooltip)?;
            return self
                .ticks
                .filter(|_| node.pending_tip_text)
                .map(|(_, now)| now);
        }
        tip.since
            .map(|since| since.saturating_add(self.tuning.tooltip.delay_ns()))
    }

    /// Starts the tooltip's enter transition when its wait ends.
    fn show_tip(&mut self, id: ElementId) {
        if self.reduce_motion {
            return;
        }
        let Some(node) = self.screen.as_mut().and_then(|node| node.find_mut(id)) else {
            return;
        };
        if let Some(enter) = node.element.style.enter {
            node.presence(enter, true);
        }
    }

    pub(super) fn tip_is_shown(&self, id: ElementId) -> bool {
        self.tip.is_some_and(|tip| tip.shown && tip.tooltip == id)
    }

    /// Places a tooltip against a painted target. Tooltips are written after the
    /// rest of the layer, so none can be an anchor target for another tooltip.
    pub(super) fn tip_anchor(
        &self,
        id: ElementId,
        size: Vec2,
        builder: &FrameBuilder<'_>,
    ) -> Option<(SceneAnchor, Rect)> {
        let tip = self.tip.filter(|tip| tip.shown && tip.tooltip == id)?;
        let target = painted(tip.target, builder)?;
        let (edge, gap) = (self.tuning.menu_edge, self.tuning.tooltip.gap);
        let x = target.x + (target.width - size.x) / 2.0;
        let dx = fit(x, size.x, self.window.size.width, edge) - x;
        let above = match tip.side.unwrap_or(TipSide::Above) {
            TipSide::Above => target.y - gap - size.y >= edge,
            TipSide::Below => {
                bottom(target) + gap + size.y > self.window.size.height - edge
                    && target.y - gap - size.y >= edge
            }
        };
        let shown = Rect {
            x: x + dx,
            ..target
        };
        let clear = self.clear_of_controls(tip.target, shown, size, gap, above, builder);
        let anchor = if above {
            SceneAnchor::new(
                tip.target,
                Vec2::new(0.5, 0.0),
                Vec2::new(0.5, 1.0),
                Vec2::new(dx, clear.y - target.y - gap),
            )
        } else {
            SceneAnchor::new(
                tip.target,
                Vec2::new(0.5, 1.0),
                Vec2::new(0.5, 0.0),
                Vec2::new(dx, bottom(clear) - bottom(target) + gap),
            )
        };
        let stands = Rect {
            x: shown.x,
            y: if above {
                clear.y - gap - size.y
            } else {
                bottom(clear) + gap
            },
            width: size.x,
            height: size.y,
        };
        // A tip pushed past its neighbours can land over a control elsewhere on the screen, such as
        // the cards of a prompt that opens under a resting pointer. Its words would overlap the
        // control's, so it waits until the pointer moves or the control has moved away.
        let root = self.screen.as_ref()?;
        let siblings = parent_of(root, tip.target).map_or(&[][..], |parent| &parent.children);
        let blocked = |node: &super::Node| {
            node.id != id
                && node.id != tip.target
                && pressable(node)
                && !siblings.iter().any(|sibling| sibling.id == node.id)
                && !contains(node, tip.target)
                && painted(node.id, builder).is_some_and(|rect| overlaps(rect, stands))
        };
        if any_node(root, &blocked) {
            return None;
        }
        Some((anchor, target))
    }

    /// The span from the top to the bottom of `target` (whose `x` is already where the tip
    /// stands) and of every pressable sibling of it and visible text line already in the frame
    /// that a tip of `size` on the chosen side would cover. A tip passes presses through to what
    /// it covers, so a control under it is still pressed while the words hide it (such as the
    /// other row of phase-stop icons), and text under it (such as combat damage or life-change
    /// floats beside an orb) would overlap the tooltip's words. The tip therefore stands past all
    /// of them.
    fn clear_of_controls(
        &self,
        target_id: ElementId,
        target: Rect,
        size: Vec2,
        gap: f32,
        above: bool,
        builder: &FrameBuilder<'_>,
    ) -> Rect {
        let siblings = self
            .screen
            .as_ref()
            .and_then(|root| parent_of(root, target_id))
            .map_or(&[][..], |parent| &parent.children);
        let max_passes = siblings.len() + builder.written_lines().count();
        let mut clear = target;
        // Each pass either takes in another obstacle or stops, so this many passes suffice.
        for _ in 0..max_passes {
            let tip = Rect {
                x: target.x,
                y: if above {
                    clear.y - gap - size.y
                } else {
                    bottom(clear) + gap
                },
                width: size.x,
                height: size.y,
            };
            let controls = siblings
                .iter()
                .filter(|child| child.id != target_id && pressable(child))
                .filter_map(|child| painted(child.id, builder));
            let text_lines = builder.written_lines().filter_map(|(line, element)| {
                if element.id == target_id || element.opacity <= 0.0 {
                    return None;
                }
                match element.clip {
                    Some(clip) => intersection(line.rect, clip),
                    None => Some(line.rect),
                }
            });
            let grown = controls
                .chain(text_lines)
                .filter(|obstacle| overlaps(*obstacle, tip))
                .fold(clear, |clear, obstacle| {
                    let top = clear.y.min(obstacle.y);
                    let bottom = bottom(clear).max(bottom(obstacle));
                    Rect {
                        y: top,
                        height: bottom - top,
                        ..clear
                    }
                });
            if grown == clear {
                break;
            }
            clear = grown;
        }
        clear
    }

    /// The tooltip on the screen that explains the element named `name`, if any.
    pub(super) fn tooltip_of(&self, name: &str, role: Role) -> Option<ElementId> {
        fn search(node: &super::Node, name: &str, role: Role) -> Option<ElementId> {
            if node.element.style.display == Display::None {
                return None;
            }
            let element = &node.element;
            if let Some(Anchor::Tip(placement)) = element.anchor
                && element.name.strip_prefix(TIP_PREFIX) == Some(name)
                && placement.is_none_or(|placement| placement.target == role)
            {
                return Some(node.id);
            }
            node.children
                .iter()
                .find_map(|child| search(child, name, role))
        }
        if name.is_empty() {
            return None;
        }
        self.screen
            .as_ref()
            .and_then(|node| search(node, name, role))
    }
}

/// The box `id` was painted in this frame, if it was.
fn painted(id: ElementId, builder: &FrameBuilder<'_>) -> Option<Rect> {
    let (_, resolved) = builder.anchor_element(&NodeRef::Id(id))?;
    Some(AnchorBox::around(resolved.corners).rect())
}

/// The node whose children include `id`, at or under `node`.
fn parent_of(node: &super::Node, id: ElementId) -> Option<&super::Node> {
    if node.children.iter().any(|child| child.id == id) {
        return Some(node);
    }
    node.children.iter().find_map(|child| parent_of(child, id))
}

/// Whether `node` or something under it is `id`.
fn contains(node: &super::Node, id: ElementId) -> bool {
    node.id == id || node.children.iter().any(|child| contains(child, id))
}

/// Whether `test` holds for `node` or something under it.
fn any_node(node: &super::Node, test: &impl Fn(&super::Node) -> bool) -> bool {
    test(node) || node.children.iter().any(|child| any_node(child, test))
}

/// Whether two boxes share some area, not just an edge.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < bottom(b) && b.y < bottom(a)
}

/// The `y` of a box's bottom edge.
fn bottom(rect: Rect) -> f32 {
    rect.y + rect.height
}
