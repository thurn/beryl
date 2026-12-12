//! The thumb and its pointer target use the viewport's retained offset.
//! Moving it updates the same content position as a wheel or focus reveal.

use super::{Layer, Node};
use crate::input::Rect;
use glam::Vec2;
use kit_base::tokens::{size, space};
use kit_frame::frame::{ElementId, Role};

struct Bar {
    top: f32,
    height: f32,
    travel: f32,
    limit: f32,
}

impl Bar {
    fn for_view(view: &Node) -> Self {
        let height = view.rect.height;
        let limit = view.most_scroll().y;
        let track = (height - size::AMETHYST_THUMB - space::S).max(0.0);
        let thumb = (track * height / (limit + height).max(1.0))
            .max(size::AMETHYST_THUMB)
            .min(track);
        let travel = track - thumb;
        Self {
            top: space::S + travel * view.scroll.y / limit.max(f32::EPSILON),
            height: thumb,
            travel,
            limit,
        }
    }
}

/// Dragging from anywhere on the thumb keeps that point under the pointer.
/// A press on the lane outside it centers the thumb on the press.
#[derive(Clone, Copy)]
pub struct ScrollThumb {
    pub id: ElementId,
    grab: f32,
    top: f32,
    points: f32,
}

impl ScrollThumb {
    #[must_use]
    pub fn offset(self, y: f32) -> Vec2 {
        Vec2::Y * ((y - self.top - self.grab) * self.points)
    }
}

impl Layer {
    #[must_use]
    pub fn scroll_thumb(&self, id: ElementId, at: Vec2) -> Option<ScrollThumb> {
        let (view, rect) = self.positioned_node(id, true)?;
        let bar = Bar::for_view(view);
        if !view.has_bar()
            || bar.travel <= 0.0
            || bar.limit <= 0.0
            || at.x < rect.x + rect.width - space::L
        {
            return None;
        }
        let distance = at.y - rect.y - bar.top;
        Some(ScrollThumb {
            id,
            grab: if (0.0..=bar.height).contains(&distance) {
                distance
            } else {
                bar.height / 2.0
            },
            top: rect.y + space::S,
            points: bar.limit / bar.travel,
        })
    }
}

impl Node {
    fn has_bar(&self) -> bool {
        self.children
            .last()
            .is_some_and(|last| last.element.role == Role::Custom("scrollbar"))
    }

    /// Only the scroll offset changes between pointer samples. Place the
    /// absolute decoration in content coordinates without recomputing text.
    pub(super) fn position_bar(&mut self) {
        if !self.has_bar() {
            return;
        }
        let bar = Bar::for_view(self);
        let Some(thumb) = self.children.last_mut() else {
            return;
        };
        let top = self.rect.y + self.scroll.y;
        let center = self.rect.x + self.rect.width - space::L / 2.0;
        thumb.rect = Rect {
            x: center - size::AMETHYST_RULE / 2.0,
            y: top + bar.top,
            width: size::AMETHYST_RULE,
            height: if bar.limit > 0.0 { bar.height } else { 0.0 },
        };
        if let Some(arrow) = thumb.children.first_mut() {
            let y = if self.scroll.y < bar.limit {
                top + self.rect.height - size::AMETHYST_THUMB
            } else {
                // Clip the arrow at the end of the viewport.
                top + self.rect.height
            };
            let x = center - arrow.rect.width / 2.0;
            for stroke in &mut arrow.children {
                stroke.rect.x += x - arrow.rect.x;
                stroke.rect.y += y - arrow.rect.y;
            }
            arrow.rect.x = x;
            arrow.rect.y = y;
        }
    }
}
