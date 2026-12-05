//! Tooltips (docs/beryl-3d.md, "Widgets"): words that explain the element the pointer rests
//! on. A tooltip is an element anywhere in the screen's tree, anchored `Anchor::Tip` and named
//! `tooltip <name>` for the element named `<name>` that it explains (`widgets::tooltip`). It is
//! hidden until the pointer rests on its target for the delay in `flat.json`. A hover tip
//! appears immediately and can prefer the space below its target, as `.tip-below` does in
//! `ui/src/design/components/tips.css`. Each tip is centred on its target with the configured gap and takes no
//! presses.

use glam::Vec2;

use super::{Layer, menu::fit};
use crate::element::{Anchor, Display, TipSide};
use crate::input::{Rect, Size};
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
        let (_, target) = builder.anchor_element(&NodeRef::Id(tip.target))?;
        let target = AnchorBox::around(target.corners).rect();
        let anchor = beside(
            tip.target,
            target,
            size,
            self.window.size,
            self.tuning.menu_edge,
            self.tuning.tooltip.gap,
            tip.side.unwrap_or(TipSide::Above),
        );
        Some((anchor, target))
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

/// Centres the tip on the target's preferred side if it fits, with an offset at the window edge.
fn beside(
    id: ElementId,
    target: Rect,
    size: Vec2,
    window: Size,
    edge: f32,
    gap: f32,
    preferred_side: TipSide,
) -> SceneAnchor {
    let x = target.x + (target.width - size.x) / 2.0;
    let dx = fit(x, size.x, window.width, edge) - x;
    let above = target.y - gap - size.y;
    let below = target.y + target.height + gap + size.y;
    let above = match preferred_side {
        TipSide::Above => above >= edge,
        TipSide::Below => below > window.height - edge && above >= edge,
    };
    if above {
        SceneAnchor::new(
            id,
            Vec2::new(0.5, 0.0),
            Vec2::new(0.5, 1.0),
            Vec2::new(dx, -gap),
        )
    } else {
        SceneAnchor::new(
            id,
            Vec2::new(0.5, 1.0),
            Vec2::new(0.5, 0.0),
            Vec2::new(dx, gap),
        )
    }
}
