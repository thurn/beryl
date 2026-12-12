//! Menu faces replace only their own box paint. The ordinary draw records
//! between faces include labels, icons and checks. They keep tree order, so
//! the next popup covers the lettering of a row beneath it.

use std::ops::Range;

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::paint::MenuSurface;
use kit_base::tokens::size;

use super::{Band, ElementId, Frame, FrameBuilder, StateBits, index};

/// Light cast by the active pointer, touch or navigation focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLight {
    /// Logical window points, with the origin at the top left.
    pub position: Vec2,
    /// From zero to one. Contact gives the strongest light.
    pub intensity: f32,
}

/// A material on the front-facing menu plane. Distances are in logical points.
/// The resolved element keeps the hit rectangle independently of elevation.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuFace {
    pub id: ElementId,
    pub material: MenuSurface,
    pub rect: Rect,
    pub clip: Option<Rect>,
    pub radius: f32,
    /// Display pixels per logical point before any renderer downsampling.
    pub scale: f32,
    pub opacity: f32,
    pub elevation: f32,
    /// Progress along the rim from zero to one, or -1 between glints.
    pub glint: f32,
    pub state: StateBits,
    pub focus_visible: bool,
    pub band: Band,
    /// The ordinary box draws that a renderer with menu lighting replaces.
    /// This interval never includes the element's content.
    pub paint: Range<u32>,
    /// Original push positions survive filtering a finished frame for inspection.
    pub(super) pushed: Range<u32>,
}

/// A contiguous part of the layer. A renderer can use the fallback records
/// for any face whose material it does not yet support.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuPaint<'a> {
    Records(Range<u32>),
    Face(&'a MenuFace),
}

impl Frame {
    /// Walk a layer in paint order without copying the draw list. If a pass
    /// boundary cuts a face in half, keep the original paint on both sides.
    pub fn menu_paint(&self, range: Range<u32>) -> impl Iterator<Item = MenuPaint<'_>> {
        let mut at = range.start;
        let end = range.end;
        let mut faces = self
            .menu_faces
            .iter()
            .filter(move |face| face.paint.start >= range.start && face.paint.end <= end)
            .peekable();
        std::iter::from_fn(move || {
            if at >= end {
                return None;
            }
            let until = faces.peek().map_or(end, |face| face.paint.start);
            if at < until {
                let records = at..until;
                at = until;
                return Some(MenuPaint::Records(records));
            }
            let face = faces.next()?;
            at = face.paint.end;
            Some(MenuPaint::Face(face))
        })
    }
}

impl FrameBuilder<'_> {
    /// Sample depth and reflections after layout has written the menu.
    pub fn menu_faces_mut(&mut self) -> &mut [MenuFace] {
        &mut self.frame.menu_faces
    }

    /// Navigation follows the current layout even when a control has no
    /// raised material of its own, for instance a row containing a checkbox.
    #[must_use]
    pub fn menu_center(&self, id: ElementId) -> Option<Vec2> {
        let node = self.frame.resolved.iter().find(|node| node.id == id)?;
        Some(node.corners.iter().copied().sum::<Vec2>() / 4.0)
    }

    /// Set the local light once for all surfaces in this frame.
    pub fn menu_light(&mut self, light: MenuLight) {
        self.frame.menu_light = Some(light);
    }

    /// Record an opted-in box while retaining the existing fallback paint.
    /// The following text and child records are written outside this call.
    pub fn menu_face(
        &mut self,
        material: MenuSurface,
        rect: Rect,
        radius: f32,
        scale: f32,
        focus_visible: bool,
        paint: impl FnOnce(&mut Self),
    ) {
        let owner = self.owner;
        let start = index(self.frame.draws.len());
        paint(self);
        let end = index(self.frame.draws.len());
        let Some(node) = self.frame.resolved.get(owner as usize) else {
            return;
        };
        if start == end || node.opacity <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let elevation = match material {
            MenuSurface::Panel => 0.0,
            MenuSurface::Field => size::AMETHYST_FIELD_DEPTH,
            MenuSurface::Button => size::AMETHYST_BUTTON_DEPTH,
            MenuSurface::Popup => size::AMETHYST_POPUP_DEPTH,
        };
        self.frame.menu_faces.push(MenuFace {
            id: node.id,
            material,
            rect,
            clip: node.clip,
            radius,
            scale,
            opacity: node.opacity,
            elevation,
            glint: -1.0,
            state: node.state,
            focus_visible: focus_visible && node.state.has(StateBits::FOCUSED),
            band: self.layer_band,
            paint: start..end,
            pushed: start..end,
        });
    }
}
