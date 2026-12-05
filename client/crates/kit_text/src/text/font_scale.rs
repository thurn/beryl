//! Font scale for interface text, in logical points before display scaling.

use parley::{PlainEditor, StyleProperty};

use super::{Block, Text, TypeStyle};

/// Scales the point values of a style. Relative line height already follows the font size.
pub(super) fn scaled_style(style: TypeStyle, factor: f32) -> TypeStyle {
    TypeStyle {
        size: style.size * factor,
        letter_spacing: style.letter_spacing * factor,
        ..style
    }
}

impl Text {
    /// Sets the multiplier used when shaping interface text. Returns whether it changed.
    pub fn set_font_scale(&mut self, factor: f32) -> bool {
        let changed = self.font_scale.to_bits() != factor.to_bits();
        self.font_scale = factor;
        changed
    }

    /// Rescales an existing editor without replacing its text, selection or composition.
    /// The editor refreshes its layout when next used.
    pub fn scale_editor(&self, editor: &mut PlainEditor<u16>, style: TypeStyle) {
        let style = scaled_style(style, self.font_scale);
        let styles = editor.edit_styles();
        styles.insert(StyleProperty::FontSize(style.size));
        styles.insert(StyleProperty::LetterSpacing(style.letter_spacing));
    }

    /// Shapes a card's tabletop labels at their authored sizes. Their glyphs are placed
    /// directly in card space, where the card's geometry determines the text size.
    pub fn unscaled_block(&mut self, text: &str, style: TypeStyle) -> &Block {
        self.block_aligned(text, style, &[], None, false, 1.0)
    }
}
