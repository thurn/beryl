//! Font scale and run-time script font registration for the flat layer.

use std::sync::Arc;

use kit_text::text::FontError;
use taffy::TaffyTree;

use super::{CONTENT, Layer, Node, TextLeaf, compute, compute_anchored};

impl Layer {
    /// Changes the interface text scale and lays the retained views out at the new size.
    pub fn set_font_scale(&mut self, factor: f32) -> bool {
        if !self.text.set_font_scale(factor) {
            return false;
        }
        self.scale_editing();
        self.relayout_text();
        true
    }

    /// Registers a script font file at run time and lays out every visible text again so it
    /// shapes with the new fallback chain.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font(&mut self, bytes: Vec<u8>) -> Result<u8, FontError> {
        self.register_font_bytes(Arc::new(bytes))
    }

    /// Like [`Layer::register_font`], sharing an existing allocation of the font file's bytes.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font_bytes(&mut self, bytes: Arc<Vec<u8>>) -> Result<u8, FontError> {
        let index = self.text.register_font_bytes(bytes)?;
        if self.editing.is_some() {
            self.editing = None;
            self.follow_focus();
        }
        self.relayout_text();
        Ok(index)
    }

    fn relayout_text(&mut self) {
        let _ = self.taffy.mark_dirty(self.root);
        if let Some(screen) = &mut self.screen {
            invalidate(&mut self.taffy, screen);
        }
        for float in &mut self.floats {
            invalidate(&mut self.taffy, &mut float.node);
        }
        // Prepared floats can appear on an animation frame, when layout is unavailable.
        let mut prepared = std::mem::take(&mut self.prepared);
        for entry in &mut prepared {
            let node = &mut entry.node;
            invalidate(&mut self.taffy, node);
            self.layout_nodes += self.dirty(node);
            compute(&mut self.taffy, &mut self.text, node.taffy, CONTENT);
            compute_anchored(&mut self.taffy, &mut self.text, node);
            self.place(node, glam::Vec2::ZERO, false, true);
        }
        self.prepared = prepared;
        self.relayout();
    }
}

fn invalidate(taffy: &mut TaffyTree<TextLeaf>, node: &mut Node) {
    node.block = None;
    if node.element.text.is_some() || node.element.anchor.is_some() {
        let _ = taffy.mark_dirty(node.taffy);
    }
    for child in &mut node.children {
        invalidate(taffy, child);
    }
}
