//! A permanent's current type line drawn over its scan's printed one, for a card whose types an
//! effect changed, as a copy of Stitcher's Supplier made by Mockingbird is a Zombie Bird.

use kit_base::atlas::FaceSize;
use kit_text::text::fonts::Font;
use tiny_skia::{Pixmap, Shader};

use super::layout::{Box2, Geometry, TextStyle};
use super::mode::{LIGHT_INK, luminance, paper};
use super::paint::{Canvas, color};
use super::{FRAMES_DRAWN, INK, with_typesetter};
use crate::encode::dimensions;
use crate::faces::MatchFace;

/// Where a scan prints its type line, as shares of the card's width (left, right) and height
/// (top, bottom): the type bar's inside from its rounded left end to just before the set
/// symbol, which stays visible. These are the modern frame's, measured on Stitcher's Supplier
/// (M19). An older frame's bar lies a little lower, and the cover still hides most of its words.
const SCAN_TYPE: [f32; 4] = [0.07, 0.82, 0.568, 0.611];

/// `pixels`, a decoded scan of `face` at `size`, with its type bar's words covered in the bar's
/// own color and the face's current type line (`FaceText::type_line`) printed there, when an
/// effect changed it (`MatchFace::printed_type_line`). The rest of the scan stays as printed.
/// `pixels` unchanged when the type line is the printed one.
#[must_use]
pub fn type_line_over(pixels: Vec<u8>, face: &MatchFace, size: FaceSize) -> Vec<u8> {
    if face.printed_type_line.is_none() {
        return pixels;
    }
    let (width, height) = dimensions(size);
    let Some(size_of) = tiny_skia::IntSize::from_wh(width, height) else {
        return pixels;
    };
    // A decoded scan is opaque, so its pixels are already premultiplied.
    let Some(pixmap) = Pixmap::from_vec(pixels, size_of) else {
        return Vec::new();
    };
    FRAMES_DRAWN.with(|drawn| drawn.set(drawn.get() + 1));
    with_typesetter(|text| {
        let card = Geometry::new(size).card;
        let [left, right, top, bottom] = SCAN_TYPE;
        let bar = Box2 {
            x: card.x + left * card.width,
            y: card.y + top * card.height,
            width: (right - left) * card.width,
            height: (bottom - top) * card.height,
        };
        let paper = paper(&pixmap, bar);
        let mut canvas = Canvas::new(pixmap);
        canvas.fill_box(bar, 0.1 * bar.height, Shader::SolidColor(color(paper, 1.0)));
        let ink = if luminance(paper) > 128.0 {
            INK
        } else {
            LIGHT_INK
        };
        // The drawn frame's type line style (`draw_frame`), at the printed line's height.
        let style = TextStyle {
            font: Font::CrimsonPro,
            weight: 650.0,
            size: 0.048 * card.width,
            line_height: 1.0,
            color: ink,
        };
        let pad = 0.012 * card.width;
        let set = text.set_line_to_fit(&face.text.type_line, style, bar.width - 2.0 * pad);
        canvas.text(&set, (bar.x + pad, bar.y + (bar.height - set.height) / 2.0));
        canvas.pixmap.take()
    })
}
