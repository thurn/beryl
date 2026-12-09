//! Full-frame Adventure rules layout: the Adventure spell's name, cost, type line and rules in a
//! distinct lower-left box alongside the permanent's rules on the right.
//!
//! When the Adventure half is active (for example, when the Adventure spell is on the stack), the
//! Adventure box is brightened with an inner highlight border and the permanent's rules half is
//! subtly dimmed, matching how Arena draws the whole Adventure card while keeping the active spell
//! immediately legible.

use kit_text::text::fonts::Font;
use tiny_skia::Shader;

use super::layout::{Box2, TextStyle, Typesetter};
use super::paint::{Canvas, color, mix, stops, vertical};
use super::{INK, Palette, frame_key, palette};
use crate::faces::{AdventureBox, AdventureFace, FaceText};

/// Draws the split lower rules area of an Adventure card: the Adventure box on the left and the
/// permanent's rules box on the right.
#[expect(
    clippy::too_many_arguments,
    reason = "shares the frame renderer's canvas, typesetter, box geometry, palette and both faces"
)]
pub(super) fn draw_adventure_rules(
    canvas: &mut Canvas,
    text: &mut Typesetter,
    rules: Box2,
    perm_palette: Palette,
    printed: &FaceText,
    adventure: &AdventureFace,
    foot: bool,
    em: f32,
) {
    let adv_width = rules.width * 0.51;
    let adv_box = Box2 {
        x: rules.x,
        y: rules.y,
        width: adv_width,
        height: rules.height,
    };
    let perm_box = Box2 {
        x: rules.x + adv_width,
        y: rules.y,
        width: rules.width - adv_width,
        height: rules.height,
    };

    let adv_active = adventure.active == AdventureBox::Adventure;
    let adv_palette = palette(frame_key(&adventure.colors, &adventure.text.type_line));

    draw_permanent_half(canvas, text, perm_box, perm_palette, printed, foot, em);
    if adv_active {
        // Dim the inactive permanent half when the Adventure spell is active.
        canvas.fill_box(
            perm_box,
            0.0,
            Shader::SolidColor(color([0x14, 0x12, 0x10], 0.22)),
        );
    }

    draw_adventure_half(
        canvas,
        text,
        adv_box,
        adv_palette,
        adventure,
        adv_active,
        em,
    );

    // Crisp divider between the Adventure box and the permanent's rules box.
    let divider_w = 0.08 * em;
    let divider = Box2 {
        x: adv_box.right() - divider_w / 2.0,
        y: rules.y,
        width: divider_w,
        height: rules.height,
    };
    canvas.fill_box(
        divider,
        0.0,
        Shader::SolidColor(color(perm_palette.rim_lo, 1.0)),
    );

    // Outer frame edge around the combined rules box, matching ordinary cards.
    canvas.edge_outside(rules, 0.0, 0.08 * 0.7 * em, color(perm_palette.rim_lo, 1.0));

    if adv_active {
        let highlight = mix(adv_palette.rim_hi, 0.55, [0xff, 0xf4, 0xc8]);
        canvas.edge_inside(adv_box, 0.0, 0.14 * em, color(highlight, 0.95));
        canvas.edge_inside(adv_box, 0.0, 0.04 * em, color(adv_palette.rim_lo, 0.9));
    } else {
        canvas.edge_inside(adv_box, 0.0, 0.06 * em, color(adv_palette.rim_lo, 0.65));
    }
}

/// The right half of the lower rules area: the permanent's rules in standard parchment, leaving
/// room at the foot for the power/toughness plaque or loyalty shield when present.
fn draw_permanent_half(
    canvas: &mut Canvas,
    text: &mut Typesetter,
    perm_box: Box2,
    perm_palette: Palette,
    printed: &FaceText,
    foot: bool,
    em: f32,
) {
    let paper = mix(perm_palette.bar, 0.44, [0xf8, 0xf5, 0xec]);
    let fill = vertical(
        perm_box,
        stops(&[(0.0, mix(paper, 0.92, [0xff; 3]), 1.0), (1.0, paper, 1.0)]),
    );
    canvas.fill_box(perm_box, 0.0, fill);
    canvas.edge_inside(
        perm_box,
        0.0,
        0.06 * 0.7 * em,
        color(perm_palette.rim_lo, 0.45),
    );
    let Some(words) = printed.rules.as_deref().filter(|w| !w.is_empty()) else {
        return;
    };
    let size = 0.64 * em;
    let bottom = if foot { 1.45 } else { 0.35 };
    let room = perm_box.inset(0.32 * size, 0.35 * size, bottom * size, 0.38 * size);
    let style = TextStyle {
        font: Font::CrimsonPro,
        weight: 500.0,
        size,
        line_height: 1.18,
        color: INK,
    };
    let set = text.set_block_to_fit(words, style, (room.width, room.height), false);
    let top = room.y + ((room.height - set.height) / 2.0).max(0.0);
    canvas.text(&set, (room.x, top));
}

/// The left half of the lower rules area: the Adventure's name and mana cost header, its type
/// line band, and its rules text on warm parchment.
fn draw_adventure_half(
    canvas: &mut Canvas,
    text: &mut Typesetter,
    adv_box: Box2,
    adv_palette: Palette,
    adventure: &AdventureFace,
    active: bool,
    em: f32,
) {
    let base_paper = mix(adv_palette.bar, 0.28, [0xf7, 0xef, 0xdd]);
    let paper = if active {
        mix(base_paper, 0.82, [0xff, 0xfd, 0xf6])
    } else {
        base_paper
    };
    let fill = vertical(
        adv_box,
        stops(&[(0.0, mix(paper, 0.9, [0xff; 3]), 1.0), (1.0, paper, 1.0)]),
    );
    canvas.fill_box(adv_box, 0.0, fill);

    let inset = if active { 0.14 * em } else { 0.06 * em };
    let inner = adv_box.inset(inset, inset, inset, inset);

    let name_bar = Box2 {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: 0.88 * em,
    };
    draw_adventure_header(canvas, text, name_bar, adv_palette, adventure, active, em);

    let rule_h = 0.045 * em;
    canvas.fill_box(
        Box2 {
            x: inner.x,
            y: name_bar.bottom(),
            width: inner.width,
            height: rule_h,
        },
        0.0,
        Shader::SolidColor(color(adv_palette.rim_lo, 0.85)),
    );

    let type_bar = Box2 {
        x: inner.x,
        y: name_bar.bottom() + rule_h,
        width: inner.width,
        height: 0.64 * em,
    };
    draw_adventure_type(
        canvas,
        text,
        type_bar,
        adv_palette,
        &adventure.text.type_line,
        em,
    );

    canvas.fill_box(
        Box2 {
            x: inner.x,
            y: type_bar.bottom(),
            width: inner.width,
            height: rule_h,
        },
        0.0,
        Shader::SolidColor(color(adv_palette.rim_lo, 0.65)),
    );

    let Some(words) = adventure.text.rules.as_deref().filter(|w| !w.is_empty()) else {
        return;
    };
    let body = Box2 {
        x: inner.x,
        y: type_bar.bottom() + rule_h,
        width: inner.width,
        height: (inner.bottom() - (type_bar.bottom() + rule_h)).max(0.0),
    };
    let size = 0.60 * em;
    let room = body.inset(0.28 * size, 0.32 * size, 0.28 * size, 0.32 * size);
    let style = TextStyle {
        font: Font::CrimsonPro,
        weight: 500.0,
        size,
        line_height: 1.16,
        color: INK,
    };
    let set = text.set_block_to_fit(words, style, (room.width, room.height), false);
    let top = room.y + ((room.height - set.height) / 2.0).max(0.0);
    canvas.text(&set, (room.x, top));
}

/// The Adventure box's top band: the Adventure's name on the left and its mana cost on the right.
fn draw_adventure_header(
    canvas: &mut Canvas,
    text: &mut Typesetter,
    bar: Box2,
    adv_palette: Palette,
    adventure: &AdventureFace,
    active: bool,
    em: f32,
) {
    let top = if active {
        mix(adv_palette.bar_hi, 0.88, [0xff, 0xfb, 0xee])
    } else {
        adv_palette.bar_hi
    };
    let bottom = mix(adv_palette.bar, 0.88, [0, 0, 0]);
    let fill = vertical(
        bar,
        stops(&[
            (0.0, top, 1.0),
            (0.5, adv_palette.bar, 1.0),
            (1.0, bottom, 1.0),
        ]),
    );
    canvas.fill_box(bar, 0.0, fill);

    let pad = 0.22 * em;
    let cost = adventure
        .text
        .mana_cost
        .as_deref()
        .filter(|c| !c.is_empty())
        .map(|cost| {
            let style = TextStyle {
                font: Font::Symbols,
                weight: 400.0,
                size: 0.50 * em,
                line_height: 1.0,
                color: INK,
            };
            text.set(cost, style, None, true)
        });
    let cost_width = cost.as_ref().map_or(0.0, |c| c.width + 0.18 * em);
    let name_room = (bar.width - 2.0 * pad - cost_width).max(0.1 * em);
    let name_style = TextStyle {
        font: Font::CrimsonPro,
        weight: 750.0,
        size: 0.68 * em,
        line_height: 1.0,
        color: INK,
    };
    let set = text.set_line_to_fit(&adventure.name, name_style, name_room);
    canvas.text(&set, (bar.x + pad, bar.y + (bar.height - set.height) / 2.0));
    if let Some(cost) = cost {
        let x = bar.right() - pad - cost.width;
        canvas.text(&cost, (x, bar.y + (bar.height - cost.height) / 2.0));
    }
}

/// The Adventure box's type line band, such as `"Instant — Adventure"`.
fn draw_adventure_type(
    canvas: &mut Canvas,
    text: &mut Typesetter,
    bar: Box2,
    adv_palette: Palette,
    type_line: &str,
    em: f32,
) {
    let top = mix(adv_palette.bar, 0.55, [0xf8, 0xf5, 0xec]);
    let bottom = mix(adv_palette.bar, 0.78, [0xf8, 0xf5, 0xec]);
    let fill = vertical(bar, stops(&[(0.0, top, 1.0), (1.0, bottom, 1.0)]));
    canvas.fill_box(bar, 0.0, fill);

    let pad = 0.22 * em;
    let style = TextStyle {
        font: Font::CrimsonPro,
        weight: 650.0,
        size: 0.54 * em,
        line_height: 1.0,
        color: INK,
    };
    let set = text.set_line_to_fit(type_line, style, (bar.width - 2.0 * pad).max(0.1 * em));
    canvas.text(&set, (bar.x + pad, bar.y + (bar.height - set.height) / 2.0));
}
