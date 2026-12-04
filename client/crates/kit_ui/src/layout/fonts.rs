//! Run-time script font registration for the flat layer.

use std::sync::Arc;

use kit_text::text::FontError;
use taffy::TaffyTree;

use super::{Layer, Node, TextLeaf};

impl Layer {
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
        let _ = self.taffy.mark_dirty(self.root);
        if let Some(screen) = &mut self.screen {
            invalidate(&mut self.taffy, screen);
        }
        for float in &mut self.floats {
            invalidate(&mut self.taffy, &mut float.node);
        }
        for prepared in &mut self.prepared {
            invalidate(&mut self.taffy, &mut prepared.node);
        }
        for departing in &mut self.departing {
            invalidate(&mut self.taffy, departing);
        }
        if self.editing.is_some() {
            self.editing = None;
            self.follow_focus();
        }
        self.relayout();
        Ok(index)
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
