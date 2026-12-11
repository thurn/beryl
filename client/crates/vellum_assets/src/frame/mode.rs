//! One mode of a modal spell drawn over its card's scan, for the mode chooser.

use kit_base::atlas::FaceSize;
use kit_text::text::fonts::Font;
use tiny_skia::{Pixmap, Shader};

use super::layout::{Box2, Geometry, TextStyle};
use super::paint::{Canvas, Rgb, color};
use super::{FRAMES_DRAWN, INK, with_typesetter};
use crate::encode::dimensions;
use crate::faces::MatchFace;

/// Where a scan prints its rules box, as shares of the card's width (left, right) and height
/// (top, bottom). These are the modern frame's, measured on Kozilek's Command (MH3); an older
/// frame's box lies a little lower and narrower, and the cover still hides most of its words.
const SCAN_RULES: [f32; 4] = [0.074, 0.926, 0.625, 0.906];

/// The ink of a mode's words on a dark rules box, such as a showcase frame's.
pub(super) const LIGHT_INK: Rgb = [0xf3, 0xee, 0xe4];

/// `pixels`, a decoded scan of `face` at `size`, with the rules box covered in its own paper
/// color and the face's one mode (`MatchFace::mode`) printed in it, left-aligned and centered
/// from top to bottom, as Arena's mode chooser shows each mode of a modal spell. `pixels`
/// unchanged when the face shows no mode.
#[must_use]
pub fn mode_over(pixels: Vec<u8>, face: &MatchFace, size: FaceSize) -> Vec<u8> {
    let Some(words) = &face.mode else {
        return pixels;
    };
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
        let [left, right, top, bottom] = SCAN_RULES;
        let rules = Box2 {
            x: card.x + left * card.width,
            y: card.y + top * card.height,
            width: (right - left) * card.width,
            height: (bottom - top) * card.height,
        };
        let paper = paper(&pixmap, rules);
        let mut canvas = Canvas::new(pixmap);
        canvas.fill_box(rules, 0.0, Shader::SolidColor(color(paper, 1.0)));
        let ink = if luminance(paper) > 128.0 {
            INK
        } else {
            LIGHT_INK
        };
        let style = TextStyle {
            font: Font::CrimsonPro,
            weight: 500.0,
            size: 0.05 * card.width,
            line_height: 1.22,
            color: ink,
        };
        let pad = 0.04 * card.width;
        let room = rules.inset(pad, pad, pad, pad);
        let set = text.set_block_to_fit(words, style, (room.width, room.height), false);
        let y = room.y + ((room.height - set.height) / 2.0).max(0.0);
        canvas.text(&set, (room.x, y));
        canvas.pixmap.take()
    })
}

/// The paper color of a box on a scan (the rules box, or the type bar): the median of its
/// pixels, which are mostly paper around the printed words, so the cover matches a white, grey
/// or dark box alike.
pub(super) fn paper(pixmap: &Pixmap, area: Box2) -> Rgb {
    let (x0, y0) = (area.x.max(0.0) as u32, area.y.max(0.0) as u32);
    let x1 = (area.right() as u32).min(pixmap.width());
    let y1 = (area.bottom() as u32).min(pixmap.height());
    let mut samples: Vec<Rgb> = (y0..y1)
        .step_by(2)
        .flat_map(|y| (x0..x1).step_by(2).map(move |x| (x, y)))
        .filter_map(|(x, y)| pixmap.pixel(x, y))
        .map(|pixel| [pixel.red(), pixel.green(), pixel.blue()])
        .collect();
    if samples.is_empty() {
        return [0xf0, 0xeb, 0xe0];
    }
    samples.sort_by(|a, b| luminance(*a).total_cmp(&luminance(*b)));
    samples[samples.len() / 2]
}

pub(super) fn luminance([r, g, b]: Rgb) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}
