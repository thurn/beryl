//! The serif face (`--font-serif`): bundled Tinos (regular, bold, italic and bold italic) on
//! every platform.

use kit_text::text::fonts::{ALL, Font};
use kit_text::text::{Text, TypeStyle};

/// The serif style at `weight`, 24 points on one line.
fn serif(weight: u16) -> TypeStyle {
    TypeStyle {
        font: Font::Serif,
        weight,
        italic: false,
        size: 24.0,
        line_height: 1.0,
        letter_spacing: 0.0,
    }
}

#[test]
fn the_serif_face_uses_bundled_tinos() {
    assert_eq!(Font::Serif.family(), "Tinos");
    // Tinos has separate static files for regular and bold.
    let (regular, bold) = (
        &ALL[usize::from(Font::Serif.face(400, false))],
        &ALL[usize::from(Font::Serif.face(700, false))],
    );
    assert!(!std::ptr::eq(regular.data, bold.data));
    assert_eq!(regular.file, "Tinos-Regular.ttf");
    assert_eq!(bold.file, "Tinos-Bold.ttf");
    assert_eq!(Font::Serif.face(600, false), Font::Serif.face(700, false));
    assert_eq!(Font::Serif.face(500, false), Font::Serif.face(400, false));
}

#[test]
fn a_serif_weight_draws_from_the_file_its_glyph_keys_name() {
    // Parley picks the file for each weight, and each placed glyph names the file it picked,
    // which the glyph's key passes on to the rasterizer: 600 is the bold, as CSS matches it when
    // only 400 and 700 exist, and as `Font::face` picks it for glyphs prepared ahead of time.
    // Tinos's files are not variable, so text shaped from one file is as wide at any weight it
    // serves, and the two files' widths differ.
    let mut text = Text::new();
    for weight in [400, 500, 600, 700] {
        let block = text.block("New Game", serif(weight), &[], None);
        let expected = Font::Serif.face(weight, false);
        assert!(
            block.glyphs.iter().all(|glyph| glyph.font == expected),
            "weight {weight}: {:?}, expected file {expected}",
            block.glyphs
        );
    }
    let mut width = |weight| text.measure("New Game", serif(weight), &[], None).0;
    let (regular, semibold, bold) = (width(400), width(600), width(700));
    assert!(
        (semibold - bold).abs() < 0.01,
        "600 is {semibold} wide, 700 {bold}"
    );
    assert!(bold > regular + 1.0, "700 is {bold} wide, 400 {regular}");
}

#[test]
fn a_serif_italic_draws_from_its_own_file() {
    // Captions are set in italic Tinos, which is narrower than upright (much narrower at 400, a
    // little at 700). Each Tinos italic face shapes and draws from its own bundled file.
    let italic = |weight| TypeStyle {
        italic: true,
        ..serif(weight)
    };
    for (weight, expected_file) in [(400, "Tinos-Italic.ttf"), (700, "Tinos-BoldItalic.ttf")] {
        let (upright, slanted) = (
            Font::Serif.face(weight, false),
            Font::Serif.face(weight, true),
        );
        assert_ne!(upright, slanted, "weight {weight}");
        assert_eq!(ALL[usize::from(slanted)].file, expected_file);
        let mut text = Text::new();
        let words = "Serif \u{b7} titles and actions";
        let block = text.block(words, italic(weight), &[], None);
        assert!(
            block.glyphs.iter().all(|glyph| glyph.font == slanted),
            "italic {weight}: {:?}, expected file {slanted}",
            block.glyphs
        );
        let (upright, slanted) = (
            text.measure(words, serif(weight), &[], None).0,
            text.measure(words, italic(weight), &[], None).0,
        );
        assert!(
            slanted + 0.1 < upright,
            "italic {slanted}, upright {upright}"
        );
    }
    // Only the serif face has italic files.
    assert_eq!(Font::OpenSans.face(400, true), Font::OpenSans as u8);
}
