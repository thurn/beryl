//! Fallback: a character a run's font lacks is shaped from the next font of the run's chain
//! that has it (`Font::chain`), and each placed glyph names the file it came from.

use kit_text::text::fonts::{ALL, Font};
use kit_text::text::{Block, FontError, Glyphs, Run, Text, TypeStyle};

/// A test font whose only character is U+3042 (HIRAGANA LETTER A), which no bundled font has.
/// `TestScript-OFL.txt` beside it says how it was made, and holds its licence.
static SCRIPT: &[u8] = include_bytes!("../fonts/TestScript.ttf");

/// Latin, then a character of the symbols font, then a character only the test font has.
const MIXED: &str = "Wa\u{e600}\u{3042}";

const BODY: TypeStyle = TypeStyle {
    font: Font::OpenSans,
    weight: 400,
    italic: false,
    size: 20.0,
    line_height: 1.2,
    letter_spacing: 0.0,
};

/// The file and glyph of each of `block`'s glyphs, left to right.
fn fonts(block: &Block) -> Vec<(u8, u16)> {
    let mut glyphs = block.glyphs.clone();
    glyphs.sort_by(|a, b| a.x.total_cmp(&b.x));
    glyphs
        .iter()
        .map(|glyph| (glyph.font, glyph.glyph))
        .collect()
}

/// The index the first script font's file takes: just past the bundled files.
fn script_file() -> u8 {
    u8::try_from(ALL.len()).unwrap()
}

#[test]
fn each_glyph_names_the_font_of_its_chain_that_has_it() {
    let mut text = Text::with_fonts(None, &[SCRIPT]);
    let block = text.block(MIXED, BODY, &[], None).clone();
    let chosen = fonts(&block);
    let files: Vec<u8> = chosen.iter().map(|(file, _)| *file).collect();
    assert_eq!(
        files,
        [
            Font::OpenSans as u8,
            Font::OpenSans as u8,
            Font::Symbols as u8,
            script_file(),
        ],
        "{chosen:?}"
    );
    // Every character has a glyph of its own, not a missing-character box.
    assert!(chosen.iter().all(|(_, glyph)| *glyph != 0), "{chosen:?}");
    // The atlas is asked for each glyph from the file that drew it.
    let mut glyphs = Glyphs::default();
    glyphs.want(&block, 2.0);
    let mut asked: Vec<u8> = glyphs.drain_wanted().map(|key| key.font).collect();
    asked.sort_unstable();
    asked.dedup();
    assert_eq!(
        asked,
        [Font::OpenSans as u8, Font::Symbols as u8, script_file()]
    );
}

#[test]
fn a_character_no_font_of_the_chain_has_is_a_missing_glyph() {
    let mut text = Text::new();
    let chosen = fonts(text.block(MIXED, BODY, &[], None));
    assert_eq!(chosen[2].0, Font::Symbols as u8, "{chosen:?}");
    assert_eq!(chosen[3].1, 0, "{chosen:?}");
}

#[test]
fn a_text_field_falls_back_as_other_text_does() {
    let mut text = Text::with_fonts(None, &[SCRIPT]);
    let mut editor = text.editor(BODY);
    editor.set_text(MIXED);
    let (fonts_cx, layouts) = text.contexts();
    let layout = editor.layout(fonts_cx, layouts).clone();
    let base = Run {
        style: BODY,
        color: None,
    };
    let block = text.plain_block(&layout, base, None);
    let files: Vec<u8> = fonts(&block).iter().map(|(file, _)| *file).collect();
    assert_eq!(
        files,
        [
            Font::OpenSans as u8,
            Font::OpenSans as u8,
            Font::Symbols as u8,
            script_file(),
        ]
    );
}

#[test]
fn registering_a_font_at_run_time_replaces_missing_glyphs_without_restarting() {
    let mut text = Text::new();
    let before = fonts(text.block(MIXED, BODY, &[], None));
    assert_eq!(before[2].0, Font::Symbols as u8, "{before:?}");
    assert_eq!(
        before[3].1, 0,
        "before registration, U+3042 is missing: {before:?}"
    );

    let index = text
        .register_font(SCRIPT.to_vec())
        .expect("valid script font registers");
    assert_eq!(index, script_file());

    let after = fonts(text.block(MIXED, BODY, &[], None));
    let files: Vec<u8> = after.iter().map(|(file, _)| *file).collect();
    assert_eq!(
        files,
        [
            Font::OpenSans as u8,
            Font::OpenSans as u8,
            Font::Symbols as u8,
            script_file(),
        ],
        "{after:?}"
    );
    assert!(
        after.iter().all(|(_, glyph)| *glyph != 0),
        "after registration, every glyph is present: {after:?}"
    );
}

#[test]
fn registering_a_bad_header_or_truncated_font_preserves_existing_fallback() {
    let mut text = Text::new();
    text.register_font(SCRIPT.to_vec()).unwrap();
    let before = fonts(text.block(MIXED, BODY, &[], None));
    assert!(
        before
            .iter()
            .any(|&(file, glyph)| file == script_file() && glyph != 0)
    );
    let mut bad_header = SCRIPT.to_vec();
    bad_header[..4].copy_from_slice(b"junk");
    for bad in [bad_header, SCRIPT[..SCRIPT.len() - 4].to_vec()] {
        assert_eq!(text.register_font(bad), Err(FontError::InvalidFont));
    }
    let reshaped = fonts(text.block(&format!("{MIXED}!"), BODY, &[], None));
    assert_eq!(&reshaped[..before.len()], before);
    assert_eq!(text.register_font(SCRIPT.to_vec()), Ok(script_file() + 1));
}

#[test]
fn japanese_text_wraps_without_spaces() {
    let font = include_bytes!("../fonts/TestJapanese.otf");
    let mut text = Text::with_fonts(None, &[font]);
    let sample = "あいうえおカキクケコ日本語山川花木水火風";
    let wide = text.block(sample, BODY, &[], None);
    assert_eq!(wide.lines.len(), 1);
    let narrow = text.block(sample, BODY, &[], Some(65.0));
    assert!(narrow.lines.len() > 1, "{:?}", narrow.lines);
    assert_eq!(narrow.glyphs.len(), sample.chars().count());
    assert!(narrow.glyphs.iter().all(|glyph| glyph.glyph != 0));
    assert!(narrow.width <= 65.0, "{}", narrow.width);
}

#[test]
fn bundled_subset_shapes_language_names_and_rare_card_characters() {
    let mut text = Text::new();
    for sample in ["日本語", "꞉ˣ"] {
        let chosen = fonts(text.block(sample, BODY, &[], None));
        assert_eq!(chosen.len(), sample.chars().count(), "{sample}: {chosen:?}");
        assert!(
            chosen
                .iter()
                .all(|&(file, glyph)| file == Font::LocaleNames as u8 && glyph != 0),
            "{sample}: {chosen:?}"
        );
    }
}
