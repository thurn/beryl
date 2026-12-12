//! Writes a flat layer in paint order, including outgoing screens and floats.

use std::cell::Cell;

use glam::Vec2;

use super::super::{Layer, Node, float::Float, geometry::corners, panel::Chain};
use super::{Drawing, FaceLayers, Look, children, intersection, own_filter, takes_press};
use crate::element::LayerDepth;
use crate::input::Rect;
use kit_base::geometry::plane::{ScreenPlane, Zoom};
use kit_frame::frame::{
    Anchored, Band, ElementId, FrameBuilder, NameRef, Place, Resolved, Show, StateBits,
};

impl Layer {
    /// Writes a flat subtree in its declared paint band.
    pub(super) fn write_node<'a>(
        &'a self,
        node: &'a Node,
        parent: u32,
        top: bool,
        look: Look<'a>,
        builder: &mut FrameBuilder,
        drawing: Drawing<'_, 'a, impl Fn(ElementId) -> StateBits + Copy>,
    ) -> Option<u32> {
        let band = match node.element.layer_depth {
            LayerDepth::AboveCards => Band::LayerControls,
            LayerDepth::Foreground => Band::Foreground,
            _ => return self.write_element(node, parent, top, look, builder, drawing),
        };
        builder.with_layer_band(band, |builder| {
            self.write_element(node, parent, top, look, builder, drawing)
        })
    }

    /// Writes the flat layer into `builder`, on the plane `camera` puts in front of the table:
    /// the floats drawn under the screen (`FloatId::under_screen`), the screen, leaving out what
    /// waits for the table to settle (`Element::waits`) unless the layer is `open`, then every
    /// other float, then the modal overlays and other children with backdrop filters.
    pub fn write(&self, builder: &mut FrameBuilder, camera: &ScreenPlane, open: bool) {
        self.write_with(builder, camera, open, None, |_| {});
    }

    /// `write`, drawing each face an element shows (`Shown::Face`) from the layers `faces`
    /// gives it. With no faces, such an element draws no face. `decorate` paints live
    /// decorations above the screen and beneath the floats and modal overlays.
    pub fn write_with(
        &self,
        builder: &mut FrameBuilder,
        camera: &ScreenPlane,
        open: bool,
        faces: Option<&FaceLayers<'_>>,
        decorate: impl FnOnce(&mut FrameBuilder<'_>),
    ) {
        // The recording path specializes away the preview callback.
        self.write_layer(builder, camera, open, faces, |_| StateBits(0), decorate);
    }

    /// Writes a toolkit preview with authored states applied to the same widgets the app uses.
    pub fn write_preview(
        &self,
        builder: &mut FrameBuilder,
        camera: &ScreenPlane,
        states: &dyn Fn(ElementId) -> StateBits,
    ) {
        self.write_layer(builder, camera, true, None, states, |_| {});
    }

    fn write_layer(
        &self,
        builder: &mut FrameBuilder,
        camera: &ScreenPlane,
        open: bool,
        faces: Option<&FaceLayers<'_>>,
        preview: impl Fn(ElementId) -> StateBits + Copy,
        decorate: impl FnOnce(&mut FrameBuilder<'_>),
    ) {
        let (tip, dropdown) = (Cell::new(None), Cell::new(None));
        let drawing = Drawing {
            menu: false,
            camera,
            preview,
            tip: &tip,
            dropdown: &dropdown,
        };
        // Two passes over the floats rather than a partition, which would allocate every frame.
        for float in (self.floats.iter()).filter(|float| float.id.under_screen()) {
            self.write_float(float, builder, drawing, open, faces);
        }
        let mut screen = None;
        let roots = self
            .departing
            .iter()
            .map(|node| (node, true))
            .chain(self.screen.iter().map(|node| (node, false)));
        for (node, departing) in roots {
            let point = match node.element.anchor {
                Some(_) => node.corner(),
                None => Some(Vec2::ZERO),
            };
            if let Some(point) = point {
                let look = Look {
                    point,
                    opacity: 1.0,
                    tint: None,
                    clip: None,
                    passes: false,
                    faces,
                    filters: Chain::default(),
                    open,
                    zoom: Zoom::IDENTITY,
                    departing,
                    icon_progress: 0.0,
                    parent_control: StateBits(0),
                };
                let written = self.write_node(node, u32::MAX, true, look, builder, drawing);
                if !departing {
                    screen = written.map(|index| (node, index));
                }
            }
        }
        decorate(builder);
        for float in (self.floats.iter()).filter(|float| !float.id.under_screen()) {
            self.write_float(float, builder, drawing, open, faces);
        }
        let mut modal = None;
        if let Some((node, index)) = screen {
            if node.element.modal && node.accepts_input(open) {
                modal = Some(index);
            }
            for (child, departing) in children(node, false)
                .filter(|(child, _)| above_floats(child) && (open || !child.element.waits))
            {
                let Some(point) = (match child.element.anchor {
                    Some(_) => child.corner(),
                    None => Some(Vec2::ZERO),
                }) else {
                    continue;
                };
                let takes_input = !departing && child.element.modal && child.accepts_input(open);
                if takes_input {
                    tip.set(None);
                }
                if !departing && over_floats(child) {
                    builder.backdrop(&child.element.style.filter, self.window.scale);
                }
                let look = Look {
                    point,
                    opacity: node.opacity(),
                    tint: None,
                    clip: None,
                    passes: node.element.style.passes,
                    faces,
                    filters: Chain::default()
                        .inner(own_filter(&node.element, StateBits::default())),
                    open,
                    zoom: Zoom::IDENTITY,
                    departing,
                    icon_progress: 0.0,
                    parent_control: StateBits(0),
                };
                let written = self.write_node(child, index, false, look, builder, drawing);
                if takes_input {
                    modal = written;
                }
            }
        }
        if let Some(open) = dropdown.take() {
            let written =
                self.write_node(open.node, open.parent, false, open.look, builder, drawing);
            // A press outside an open list closes it and does nothing else, so nothing else
            // takes input, unless a modal over the screen holds it.
            modal = modal.or(written);
        }
        if let Some(tip) = tip.take() {
            self.write_tip(tip, builder, drawing);
        }
        if let Some(root) = modal {
            builder.restrict_input(root);
        }
    }

    fn write_float<'a>(
        &'a self,
        float: &'a Float,
        builder: &mut FrameBuilder,
        drawing: Drawing<'_, 'a, impl Fn(ElementId) -> StateBits + Copy>,
        open: bool,
        faces: Option<&'a FaceLayers<'a>>,
    ) {
        let rect = float.node.rect;
        let Some(corner) = float.corner() else {
            return;
        };
        let zoom = Zoom::around(
            corner + Vec2::new(rect.width, rect.height) / 2.0,
            float.look.scale,
        );
        let camera = drawing.camera.with_zoom(zoom);
        let look = Look {
            point: corner,
            opacity: float.look.opacity,
            tint: float.look.tint,
            clip: None,
            passes: false,
            faces,
            filters: Chain::default(),
            open,
            zoom,
            departing: false,
            icon_progress: float.look.icon_progress,
            parent_control: StateBits(0),
        };
        let element = self.write_node(
            &float.node,
            u32::MAX,
            true,
            look,
            builder,
            Drawing {
                camera: &camera,
                ..drawing
            },
        );
        if let (Some(element), Some(anchor)) = (element, &float.binding) {
            builder.anchored(Anchored {
                element,
                anchor: anchor.clone(),
                size: float.size(),
                scale: float.look.scale,
            });
        }
    }
}

/// Visible modal overlays and table dimming are painted in front of the screen and floats.
pub(in crate::layout) fn above_floats(node: &Node) -> bool {
    node.element.modal
        || (node.element.anchor.is_some()
            && (node.element.layer_depth == LayerDepth::Dimming || over_floats(node)))
}

/// An anchored screen child with a backdrop filter also filters any floats beneath it.
fn over_floats(node: &Node) -> bool {
    let style = &node.element.style;
    node.element.anchor.is_some() && style.backdrop && !style.filter.is_empty()
}

impl Node {
    /// Resolve even a row outside its viewport so navigation can reveal it.
    pub(super) fn resolve(
        &self,
        parent: u32,
        painted: Rect,
        state: StateBits,
        look: &Look<'_>,
        builder: &mut FrameBuilder,
    ) -> (u32, bool) {
        let element = &self.element;
        let visible = painted.width > 0.0
            && painted.height > 0.0
            && look
                .clip
                .is_none_or(|(clip, _)| intersection(clip.bounds, painted).is_some());
        let index = builder.resolved(
            &element.name,
            Resolved {
                id: self.id,
                parent,
                role: element.role,
                name: NameRef::default(),
                place: Place::Layer,
                pose: None,
                corners: corners(painted, element.show.map_or(0.0, Show::turn)),
                depth: 0.0,
                opacity: look.opacity,
                clip: look.clip.map(|(clip, _)| clip.bounds),
                interactive: visible && takes_press(element, look),
                state,
                face: None,
                count: 1,
                annotations: Default::default(),
            },
        );
        if !look.departing
            && let Some(show) = element.show
        {
            builder.shows(index, show.object_id());
        }
        (index, visible)
    }
}
