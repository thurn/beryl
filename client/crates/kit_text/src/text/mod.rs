//! Text layout with parley (docs/vellum-3d.md, "Text"). Only `Client::handle` lays out text: it
//! shapes each text once, breaks it into lines at the width the layout gives it, and keeps the
//! result as plain numbers, so `Client::frame` reads glyph positions and never calls parley.
//!
//! Bundled fonts and registered script fonts are used (`fonts`, `faces`); parley is built
//! without its `system` feature. Each run uses its family, then the symbols font, then
//! registered script fonts. A character absent from the chain uses the missing-character glyph.

pub use kit_base::typography::{TypeStyle, fonts};
mod faces;
mod font_scale;
pub mod glyphs;
mod symbols;
mod truncate;

pub use faces::{Faces, FontError};
pub use symbols::{IconResolver, InlineIcon};
pub use truncate::Truncate;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use parley::{
    FontContext, FontStyle, FontWeight, InlineBox, Layout, LayoutContext, LineHeight, PlainEditor,
    PositionedLayoutItem, StyleProperty, VerticalAlign,
};

use fonts::Font;
pub use glyphs::{Glyphs, blurred as blurred_glyph_key, key as glyph_key};
use kit_base::geometry::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct StyleKey {
    font: Font,
    weight: u16,
    italic: bool,
    size: u32,
    line_height: u32,
    letter_spacing: u32,
}

impl From<TypeStyle> for StyleKey {
    /// The style as a key that orders and compares exactly.
    fn from(style: TypeStyle) -> Self {
        StyleKey {
            font: style.font,
            weight: style.weight,
            italic: style.italic,
            size: style.size.to_bits(),
            line_height: style.line_height.to_bits(),
            letter_spacing: style.letter_spacing.to_bits(),
        }
    }
}

/// A styled span as a key that orders and compares exactly.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SpanKey {
    start: u32,
    end: u32,
    style: StyleKey,
    color: Option<[u8; 4]>,
}

/// What a laid-out text is cached by: its words, style, spans and font scale.
type TextKey = (String, StyleKey, Vec<SpanKey>, u32);

/// One text broken into lines at one width, in logical points from the top left corner of the
/// box it was laid out for.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// The width it was broken at, or `None` for no limit.
    pub max_width: Option<f32>,
    /// Whether each line is already centered inside `max_width`.
    pub centered: bool,
    /// The width of its widest line and the height of all its lines.
    pub width: f32,
    pub height: f32,
    /// Each line: its box, its part of the text and its baseline.
    pub lines: Vec<Line>,
    /// How the glyphs of run 0 look: the text's own style.
    pub base: Run,
    /// How the glyphs of each later run look, from run 1: each styled span's, then one for the
    /// glyph of each inline icon. Plain text has none, and allocates nothing for them.
    pub runs: Vec<Run>,
    pub glyphs: Vec<PlacedGlyph>,
    /// The disc of each inline icon, drawn under its glyph.
    pub symbols: Vec<Symbol>,
    /// The text the block was shaped from when it is not the text that was asked for: a text
    /// cut to its box and ended with an ellipsis (`Text::truncated`). Its lines' byte ranges
    /// are in this text, written as `Text::shaped_words` writes it.
    pub shown: Option<String>,
}

impl Block {
    /// The look of the glyphs of run `index`.
    #[must_use]
    pub fn run(&self, index: u16) -> &Run {
        match index {
            0 => &self.base,
            later => &self.runs[usize::from(later) - 1],
        }
    }
}

/// One laid-out line of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// Its box: as wide as its glyphs and as tall as the line.
    pub rect: Rect,
    /// The byte range of the line in the text the block was shaped from, with each inline icon
    /// as one object character (`Text::shaped_words`).
    pub start: u32,
    pub end: u32,
    /// The baseline's distance below the block's top, in logical points.
    pub baseline: f32,
}

impl Line {
    /// The line's words in `words`, the text its block was shaped from as `shaped_words`
    /// writes it; empty when `words` is not that text.
    #[must_use]
    pub fn words<'a>(&self, words: &'a str) -> &'a str {
        words
            .get(self.start as usize..self.end as usize)
            .unwrap_or("")
    }
}

/// `text` with each of its symbol `tokens` replaced by one object character, as
/// `shaped_words` writes it, putting where each object character lands in `objects`.
fn words_of<'a>(text: &'a str, tokens: &[Range<usize>], objects: &mut Vec<usize>) -> Cow<'a, str> {
    if tokens.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut words = String::with_capacity(text.len());
    let mut from = 0;
    for token in tokens {
        words.push_str(&text[from..token.start]);
        objects.push(words.len());
        words.push(symbols::OBJECT);
        from = token.end;
    }
    words.push_str(&text[from..]);
    Cow::Owned(words)
}

/// The look of some of a block's glyphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    /// The style at the logical size used for shaping and glyph rasterization.
    pub style: TypeStyle,
    /// Their color, or `None` for the color of the element that shows the text.
    pub color: Option<[u8; 4]>,
}

/// A glyph of a laid-out text: which glyph of which font file, the run it belongs to, and where
/// its pen position on the baseline lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedGlyph {
    /// The index of the file parley drew the glyph from (`Faces::file`): one of its run's
    /// font's chain, which is not the run's own font when that font lacks the character.
    pub font: u8,
    pub glyph: u16,
    /// Its run, which [`Block::run`] gives the look of.
    pub run: u16,
    pub x: f32,
    pub y: f32,
}

/// The disc an inline icon is drawn on: an inline box the size of its line's em.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Symbol {
    pub rect: Rect,
    pub color: [u8; 4],
}

/// A inline icon of a shaped text, before the text is broken into lines: its disc's color and
/// its glyph, laid out in a box `em` wide with its top left corner at the origin.
struct ShapedSymbol {
    color: [u8; 4],
    em: f32,
    glyphs: Vec<PlacedGlyph>,
}

/// A text shaped once, with each width it has been broken at.
struct Shaped {
    layout: Layout<u16>,
    base: Run,
    runs: Vec<Run>,
    symbols: Vec<ShapedSymbol>,
    breaks: Vec<Block>,
    /// Whether the current layout pass has used it; a pass drops those it has not.
    used: bool,
}

/// The fonts, parley's scratch space and the shaped texts.
pub struct Text {
    fonts: FontContext,
    layouts: LayoutContext<u16>,
    faces: Faces,
    icons: Option<IconResolver>,
    font_scale: f32,
    shaped: BTreeMap<TextKey, Shaped>,
    /// Texts shaped since the counter was last taken.
    runs: u32,
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

impl Text {
    /// A font context holding only the bundled fonts, with system fonts switched off.
    #[must_use]
    pub fn new() -> Self {
        Self::with_icons(None)
    }

    /// A shaper with an optional resolver for named inline icons.
    #[must_use]
    pub fn with_icons(icons: Option<IconResolver>) -> Self {
        Self::with_fonts(icons, &[])
    }

    /// A shaper with an optional icon resolver whose chains end with each of `scripts`, a
    /// script font's file (`Faces::bundled`).
    #[must_use]
    pub fn with_fonts(icons: Option<IconResolver>, scripts: &[&'static [u8]]) -> Self {
        let (fonts, faces) = Faces::bundled(scripts);
        Self {
            fonts,
            layouts: LayoutContext::new(),
            faces,
            icons,
            font_scale: 1.0,
            shaped: BTreeMap::new(),
            runs: 0,
        }
    }

    /// Registers a script font file at run time, appends it after the symbols font in every
    /// family's fallback chain, clears the shaped-text cache so later layout uses it, and returns
    /// its file index.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font(&mut self, bytes: Vec<u8>) -> Result<u8, FontError> {
        self.register_font_bytes(Arc::new(bytes))
    }

    /// Like [`Text::register_font`], sharing an existing allocation of the font file's bytes.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    pub fn register_font_bytes(&mut self, bytes: Arc<Vec<u8>>) -> Result<u8, FontError> {
        let index = self.faces.register_font(&mut self.fonts, bytes)?;
        self.shaped.clear();
        Ok(index)
    }

    /// How large `text` in `style`, with `spans` styled apart, is when broken at `max_width`,
    /// or on one line with `None`.
    pub fn measure(
        &mut self,
        text: &str,
        style: TypeStyle,
        spans: &[Span],
        max_width: Option<f32>,
    ) -> (f32, f32) {
        let block = self.block(text, style, spans, max_width);
        (block.width, block.height)
    }

    /// `text` in `style`, with `spans` styled apart, broken into lines at `max_width`. Each
    /// named icon is shaped by the configured resolver. The shaped text and its line breaks
    /// are cached.
    pub fn block(
        &mut self,
        text: &str,
        style: TypeStyle,
        spans: &[Span],
        max_width: Option<f32>,
    ) -> &Block {
        self.block_aligned(text, style, spans, max_width, false, self.font_scale)
    }

    /// Like `block`, with each line centered inside `width`.
    pub fn centered(&mut self, text: &str, style: TypeStyle, spans: &[Span], width: f32) -> &Block {
        self.block_aligned(text, style, spans, Some(width), true, self.font_scale)
    }

    fn block_aligned(
        &mut self,
        text: &str,
        style: TypeStyle,
        spans: &[Span],
        max_width: Option<f32>,
        centered: bool,
        font_scale: f32,
    ) -> &Block {
        let key = (
            text.to_owned(),
            style.into(),
            (spans.iter())
                .map(|span| SpanKey {
                    start: span.range.start,
                    end: span.range.end,
                    style: span.style.into(),
                    color: span.color,
                })
                .collect(),
            font_scale.to_bits(),
        );
        if !self.shaped.contains_key(&key) {
            let shaped = self.shape(text, style, spans, font_scale);
            self.shaped.insert(key.clone(), shaped);
        }
        let shaped = self.shaped.get_mut(&key).expect("inserted above");
        shaped.used = true;
        let found = shaped
            .breaks
            .iter()
            .position(|block| block.max_width == max_width && block.centered == centered);
        let at = found.unwrap_or_else(|| {
            use parley::{Alignment, AlignmentOptions};
            let alignment = if centered {
                Alignment::Center
            } else {
                Alignment::Start
            };
            shaped
                .layout
                .set_alignment(alignment, AlignmentOptions::default());
            shaped.layout.break_all_lines(max_width);
            let block = block_of(shaped, &self.faces, max_width, centered);
            shaped.breaks.push(block);
            shaped.breaks.len() - 1
        });
        &shaped.breaks[at]
    }

    /// Number of shaped text entries currently in the cache.
    #[must_use]
    pub fn cached_len(&self) -> usize {
        self.shaped.len()
    }

    /// Drops every text the pass since the last call has not used, and returns how many texts
    /// were shaped since then.
    pub fn end_pass(&mut self) -> u32 {
        self.shaped
            .retain(|_, shaped| std::mem::take(&mut shaped.used));
        std::mem::take(&mut self.runs)
    }

    /// Returns how many texts were shaped since the last call, and drops none.
    pub fn take_runs(&mut self) -> u32 {
        std::mem::take(&mut self.runs)
    }

    /// A parley editor that lays a text field's text out in `style`, as `block` lays out every
    /// other interface text, with the current font scale and no rounding to whole pixels.
    pub fn editor(&self, style: TypeStyle) -> PlainEditor<u16> {
        let style = font_scale::scaled_style(style, self.font_scale);
        let mut editor = PlainEditor::new(style.size);
        editor.set_quantize(false);
        let family = self.faces.owned_family(style.font);
        let styles = editor.edit_styles();
        styles.insert(StyleProperty::Brush(0));
        styles.insert(StyleProperty::FontFamily(family));
        styles.insert(StyleProperty::FontWeight(FontWeight::new(f32::from(
            style.weight,
        ))));
        styles.insert(StyleProperty::FontStyle(font_style(style)));
        styles.insert(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height,
        )));
        styles.insert(StyleProperty::LetterSpacing(style.letter_spacing));
        editor
    }

    /// The lines and glyphs of `layout`, laid out by an editor from [`Text::editor`] and already
    /// broken at `max_width`, every glyph in the look `base`: a text field's text, with no spans
    /// or inline icons.
    #[must_use]
    pub fn plain_block(&self, layout: &Layout<u16>, base: Run, max_width: Option<f32>) -> Block {
        let base = Run {
            style: font_scale::scaled_style(base.style, self.font_scale),
            ..base
        };
        plain_block(layout, &self.faces, base, max_width)
    }

    /// The font and layout contexts an editor from `editor` lays its text out with.
    pub fn contexts(&mut self) -> (&mut FontContext, &mut LayoutContext<u16>) {
        (&mut self.fonts, &mut self.layouts)
    }

    /// The text whose byte offsets a shaped line uses, with one object character per icon.
    #[must_use]
    pub fn shaped_words<'a>(&self, text: &'a str) -> Cow<'a, str> {
        words_of(text, &self.icon_ranges(text), &mut Vec::new())
    }

    fn icon_ranges(&self, text: &str) -> Vec<Range<usize>> {
        if self.icons.is_some() {
            symbols::tokens(text)
        } else {
            Vec::new()
        }
    }

    /// Shapes `text` with its spans in one paragraph. Each icon is replaced by one inline box
    /// the size of the current em, with its glyph shaped separately.
    fn shape(&mut self, text: &str, style: TypeStyle, spans: &[Span], font_scale: f32) -> Shaped {
        self.runs += 1;
        let style = font_scale::scaled_style(style, font_scale);
        let tokens = self.icon_ranges(text);
        // Where each symbol's object character lands in `words`.
        let mut objects = Vec::with_capacity(tokens.len());
        let words = words_of(text, &tokens, &mut objects);
        // A byte offset of `text` as one of `words`: one inside a symbol goes to the symbol's
        // start, or its end for the end of a range.
        let moved = |offset: usize, end: bool| {
            let mut shift = 0;
            for (token, &object) in tokens.iter().zip(&objects) {
                if offset >= token.end {
                    shift += token.len() - symbols::OBJECT.len_utf8();
                } else if offset > token.start {
                    return object + if end { symbols::OBJECT.len_utf8() } else { 0 };
                } else {
                    break;
                }
            }
            offset - shift
        };
        // The style in force at a byte of `text`: the last span over it, or the text's own.
        let style_at = |offset: usize| {
            (spans.iter().rev())
                .find(|span| (span.range.start as usize..span.range.end as usize).contains(&offset))
                .map_or(style, |span| {
                    font_scale::scaled_style(span.style, font_scale)
                })
        };
        let mut runs = Vec::with_capacity(spans.len() + tokens.len());
        runs.extend(spans.iter().map(|span| Run {
            style: font_scale::scaled_style(span.style, font_scale),
            color: span.color,
        }));
        let mut shaped_symbols = Vec::with_capacity(tokens.len());
        let mut boxes = Vec::with_capacity(tokens.len());
        for (index, (token, &object)) in tokens.iter().zip(&objects).enumerate() {
            let resolve = self
                .icons
                .expect("only a shaper with a resolver has icon ranges");
            let symbol = resolve(&text[token.start + 1..token.end - 1]);
            let around = style_at(token.start);
            let em = around.size;
            let run = u16::try_from(runs.len() + 1).expect("a text has fewer than 65,536 runs");
            let (shaped, run) = self.shape_symbol(symbol, around, run);
            runs.push(run);
            shaped_symbols.push(shaped);
            boxes.push(InlineBox {
                id: index as u64,
                index: object,
                width: em,
                height: em,
                baseline: Some(em * (1.0 - symbols::DROP)),
                vertical_align: VerticalAlign::BASELINE,
            });
        }
        let ranges: Vec<(Range<usize>, TypeStyle)> = (spans.iter())
            .map(|span| {
                let range =
                    moved(span.range.start as usize, false)..moved(span.range.end as usize, true);
                (range, font_scale::scaled_style(span.style, font_scale))
            })
            .collect();
        let mut builder = self.builder(&words, style, &ranges);
        for inline in boxes {
            builder.push_inline_box(inline);
        }
        Shaped {
            layout: builder.build(&*words),
            base: Run { style, color: None },
            runs,
            symbols: shaped_symbols,
            breaks: Vec::new(),
            used: false,
        }
    }

    /// The disc and glyph of an icon in a line of style `around`.
    fn shape_symbol(
        &mut self,
        icon: InlineIcon<'_>,
        around: TypeStyle,
        run: u16,
    ) -> (ShapedSymbol, Run) {
        let em = around.size;
        let (letters, font) = icon.glyph;
        let glyph_style = TypeStyle {
            font: font.unwrap_or(around.font),
            weight: 400,
            italic: false,
            size: em * symbols::GLYPH_SIZE,
            line_height: 1.0 / symbols::GLYPH_SIZE,
            letter_spacing: 0.0,
        };
        let mut layout = self.builder_layout(&letters, glyph_style, &[]);
        layout.break_all_lines(None);
        let left = (em - layout.width()) / 2.0;
        let top = (em - layout.height()) / 2.0;
        let mut glyphs = Vec::with_capacity(1);
        for_each_glyph(&layout, &self.faces, |_, font, glyph, x, y| {
            glyphs.push(PlacedGlyph {
                font,
                glyph,
                run,
                x: left + x,
                y: top + y,
            });
        });
        (
            ShapedSymbol {
                color: icon.background,
                em,
                glyphs,
            },
            Run {
                style: glyph_style,
                color: Some(icon.ink),
            },
        )
    }

    /// A layout of `text` in `style`, with `ranges` styled apart, and nothing more.
    fn builder_layout(
        &mut self,
        text: &str,
        style: TypeStyle,
        ranges: &[(Range<usize>, TypeStyle)],
    ) -> Layout<u16> {
        self.builder(text, style, ranges).build(text)
    }

    /// A builder for `text` in `style`, with each of `ranges` in its own style. The brush of a
    /// glyph is its run's index: 0 for `style`, and one past a range's index for its range.
    fn builder<'a>(
        &'a mut self,
        text: &'a str,
        style: TypeStyle,
        ranges: &[(Range<usize>, TypeStyle)],
    ) -> parley::RangedBuilder<'a, u16> {
        let mut builder = self
            .layouts
            .ranged_builder(&mut self.fonts, text, 1.0, false);
        let family = |font: Font| self.faces.family(font);
        builder.push_default(StyleProperty::Brush(0));
        builder.push_default(StyleProperty::FontFamily(family(style.font)));
        builder.push_default(StyleProperty::FontSize(style.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(f32::from(
            style.weight,
        ))));
        builder.push_default(StyleProperty::FontStyle(font_style(style)));
        builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
            style.line_height,
        )));
        builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        for (index, (range, span)) in ranges.iter().enumerate() {
            let brush = u16::try_from(index + 1).expect("a text has fewer than 65,536 spans");
            builder.push(StyleProperty::Brush(brush), range.clone());
            builder.push(StyleProperty::FontFamily(family(span.font)), range.clone());
            builder.push(StyleProperty::FontSize(span.size), range.clone());
            builder.push(
                StyleProperty::FontWeight(FontWeight::new(f32::from(span.weight))),
                range.clone(),
            );
            builder.push(StyleProperty::FontStyle(font_style(*span)), range.clone());
            builder.push(
                StyleProperty::LineHeight(LineHeight::FontSizeRelative(span.line_height)),
                range.clone(),
            );
            builder.push(
                StyleProperty::LetterSpacing(span.letter_spacing),
                range.clone(),
            );
        }
        builder
    }
}

/// Calls `each` with the brush, font file, glyph and pen position of every glyph of `layout`,
/// which has been broken into lines and shaped with `faces`.
fn for_each_glyph(
    layout: &Layout<u16>,
    faces: &Faces,
    mut each: impl FnMut(u16, u8, u16, f32, f32),
) {
    for line in layout.lines() {
        for item in line.items() {
            if let PositionedLayoutItem::GlyphRun(run) = item {
                let brush = run.style().brush;
                let font = faces.file(run.run().font());
                for glyph in run.positioned_glyphs() {
                    let id = u16::try_from(glyph.id).expect("an OpenType glyph id fits 16 bits");
                    each(brush, font, id, glyph.x, glyph.y);
                }
            }
        }
    }
}

/// The lines and glyphs of `layout`, already broken at `max_width`, every glyph in the look
/// `base`: a text field's text as its editor laid it out with `faces` (`Text::plain_block`),
/// with no spans or inline icons.
fn plain_block(layout: &Layout<u16>, faces: &Faces, base: Run, max_width: Option<f32>) -> Block {
    let mut block = Block {
        max_width,
        centered: false,
        width: 0.0,
        height: layout.height(),
        lines: Vec::new(),
        base,
        runs: Vec::new(),
        glyphs: Vec::new(),
        symbols: Vec::new(),
        shown: None,
    };
    for line in layout.lines() {
        add_line(&mut block, &line);
    }
    for_each_glyph(layout, faces, |run, font, glyph, x, y| {
        block.glyphs.push(PlacedGlyph {
            font,
            glyph,
            run,
            x,
            y,
        });
    });
    block
}

/// Adds `line`'s box to `block`, widening the block to it.
fn add_line(block: &mut Block, line: &parley::Line<'_, u16>) {
    let metrics = line.metrics();
    let width = metrics.advance - metrics.hanging_advance;
    block.width = block.width.max(width);
    let range = line.text_range();
    let offset = |at: usize| u32::try_from(at).expect("a text is under 4 GB");
    block.lines.push(Line {
        rect: Rect {
            x: metrics.offset,
            y: metrics.block_min_coord,
            width,
            height: metrics.block_max_coord - metrics.block_min_coord,
        },
        start: offset(range.start),
        end: offset(range.end),
        baseline: metrics.baseline,
    });
}

/// The lines, glyphs and symbols of a shaped text already broken at `max_width`.
fn block_of(shaped: &Shaped, faces: &Faces, max_width: Option<f32>, centered: bool) -> Block {
    let layout = &shaped.layout;
    let mut block = Block {
        max_width,
        centered,
        width: 0.0,
        height: layout.height(),
        lines: Vec::new(),
        base: shaped.base,
        runs: shaped.runs.clone(),
        glyphs: Vec::new(),
        symbols: Vec::new(),
        shown: None,
    };
    for line in layout.lines() {
        add_line(&mut block, &line);
        for item in line.items() {
            let PositionedLayoutItem::InlineBox(inline) = item else {
                continue;
            };
            let Some(symbol) = usize::try_from(inline.id)
                .ok()
                .and_then(|id| shaped.symbols.get(id))
            else {
                continue;
            };
            block.symbols.push(Symbol {
                rect: Rect {
                    x: inline.x,
                    y: inline.y,
                    width: symbol.em,
                    height: symbol.em,
                },
                color: symbol.color,
            });
            block
                .glyphs
                .extend(symbol.glyphs.iter().map(|glyph| PlacedGlyph {
                    x: inline.x + glyph.x,
                    y: inline.y + glyph.y,
                    ..*glyph
                }));
        }
    }
    for_each_glyph(layout, faces, |run, font, glyph, x, y| {
        block.glyphs.push(PlacedGlyph {
            font,
            glyph,
            run,
            x,
            y,
        });
    });
    block
}

/// The parley font style that shapes `style` with the file [`Font::face`] draws it from: italic
/// only when that file is an italic one, so a font with no italic file is shaped upright, as
/// it is drawn, and parley synthesizes no slant.
fn font_style(style: TypeStyle) -> FontStyle {
    if style.italic && style.font.face(style.weight, true) != style.font.face(style.weight, false) {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
}

/// A styled run of an element's text.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    /// The run's bytes in the element's `text`.
    pub range: Range<u32>,
    pub style: TypeStyle,
    /// The run's color in place of the element's own.
    pub color: Option<[u8; 4]>,
}
